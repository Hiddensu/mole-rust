//! 实时系统状态采集。
//!
//! UI 线程绝不直接查询系统：由后台采样器每 1.5s 刷新一次快照，
//! 界面只读快照，保证渲染帧率稳定。

use std::time::Instant;
use sysinfo::{Disks, Networks, ProcessesToUpdate, System};

#[derive(Clone, Default, Debug)]
pub struct DiskInfo {
    pub name: String,
    pub mount: String,
    pub total: u64,
    pub available: u64,
    pub fs: String,
    pub removable: bool,
}

impl DiskInfo {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }
    pub fn ratio(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            self.used() as f32 / self.total as f32
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub pid: u32,
    pub name: String,
    pub cpu: f32,
    pub mem: u64,
}

#[derive(Clone, Default, Debug)]
pub struct Snapshot {
    pub cpu: f32,
    pub cores: usize,
    pub mem_used: u64,
    pub mem_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    pub disks: Vec<DiskInfo>,
    /// 瞬时速率（字节/秒）
    pub net_rx: u64,
    pub net_tx: u64,
    /// 累计流量
    pub net_rx_total: u64,
    pub net_tx_total: u64,
    pub uptime: u64,
    pub load1: f64,
    pub load5: f64,
    pub load15: f64,
    pub procs: Vec<ProcInfo>,
    pub proc_count: usize,
}

impl Snapshot {
    pub fn mem_ratio(&self) -> f32 {
        if self.mem_total == 0 {
            0.0
        } else {
            self.mem_used as f32 / self.mem_total as f32
        }
    }

    /// 主磁盘（挂载点 `/`）。
    pub fn root_disk(&self) -> Option<&DiskInfo> {
        self.disks.iter().find(|d| d.mount == "/")
    }
}

/// 静态硬件信息（只查一次）。
#[derive(Clone, Default, Debug)]
pub struct HostInfo {
    pub model: String,
    pub chip: String,
    pub os_version: String,
    pub build: String,
    pub hostname: String,
    pub arch: String,
}

impl HostInfo {
    pub fn detect() -> Self {
        let model = crate::platform::sysctl("hw.model");
        let mut chip = crate::platform::sysctl("machdep.cpu.brand_string");
        if chip.is_empty() {
            chip = crate::platform::sysctl("hw.chipname");
        }
        // Apple Silicon 上品牌串可能是空或 "Apple processor"
        if chip.trim().is_empty() || chip.contains("Apple processor") {
            chip = "Apple Silicon".to_string();
        }
        let os_version = crate::platform::run_shell("sw_vers -productVersion")
            .unwrap_or_default()
            .trim()
            .to_string();
        let build = crate::platform::run_shell("sw_vers -buildVersion")
            .unwrap_or_default()
            .trim()
            .to_string();
        let hostname = crate::platform::run_shell("scutil --get ComputerName")
            .unwrap_or_default()
            .trim()
            .to_string();

        Self {
            model,
            chip,
            os_version,
            build,
            hostname,
            arch: std::env::consts::ARCH.to_string(),
        }
    }

    /// 友好的芯片名：M4 Pro / Intel Core i7 之类。
    pub fn friendly_chip(&self) -> String {
        let c = self.chip.trim();
        if c.is_empty() {
            return self.arch.clone();
        }
        c.replace("(R)", "").replace("(TM)", "").trim().to_string()
    }
}

pub struct Sampler {
    sys: Option<System>,
    nets: Option<Networks>,
    disks: Option<Disks>,
    last_rx: u64,
    last_tx: u64,
    last_at: Instant,
    pub host: HostInfo,
}

impl Sampler {
    pub fn new() -> Self {
        let mut sys = System::new().ok();
        if let Some(s) = &mut sys {
            s.refresh_memory();
            s.refresh_cpu_all();
            s.refresh_processes(ProcessesToUpdate::All, true);
        }
        let nets = Networks::new_with_refreshed_list().ok();
        let disks = Disks::new_with_refreshed_list().ok();

        let mut me = Self {
            sys,
            nets,
            disks,
            last_rx: 0,
            last_tx: 0,
            last_at: Instant::now(),
            host: HostInfo::detect(),
        };
        let (rx, tx) = me.net_totals();
        me.last_rx = rx;
        me.last_tx = tx;
        me
    }

    fn net_totals(&self) -> (u64, u64) {
        let Some(nets) = &self.nets else {
            return (0, 0);
        };
        let mut rx = 0u64;
        let mut tx = 0u64;
        for (name, data) in nets {
            let n = name.to_string_lossy();
            if n.starts_with("lo") || n.starts_with("gif") || n.starts_with("stf") {
                continue;
            }
            rx += data.total_received();
            tx += data.total_transmitted();
        }
        (rx, tx)
    }

    pub fn sample(&mut self) -> Snapshot {
        let mut snap = Snapshot::default();

        if let Some(sys) = &mut self.sys {
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            sys.refresh_processes(ProcessesToUpdate::All, true);

            snap.cpu = sys.global_cpu_usage();
            snap.cores = sys.cpus().len();
            snap.mem_total = sys.total_memory();
            snap.mem_used = sys.used_memory();
            snap.swap_total = sys.total_swap();
            snap.swap_used = sys.used_swap();
            snap.proc_count = sys.processes().len();

            let mut procs: Vec<ProcInfo> = sys
                .processes()
                .iter()
                .map(|(pid, p)| ProcInfo {
                    pid: pid.as_u32(),
                    name: p.name().to_string_lossy().to_string(),
                    cpu: p.cpu_usage(),
                    mem: p.memory(),
                })
                .collect();
            procs.sort_by(|a, b| b.mem.cmp(&a.mem));
            procs.truncate(8);
            snap.procs = procs;
        }

        if let Ok(up) = System::uptime() {
            snap.uptime = up;
        }
        if let Ok(la) = System::load_average() {
            snap.load1 = la.one;
            snap.load5 = la.five;
            snap.load15 = la.fifteen;
        }

        if let Some(disks) = &mut self.disks {
            disks.refresh(true);
            snap.disks = disks
                .iter()
                .filter(|d| d.total_space() > 0)
                .map(|d| DiskInfo {
                    name: d.name().to_string_lossy().to_string(),
                    mount: d.mount_point().to_string_lossy().to_string(),
                    total: d.total_space(),
                    available: d.available_space(),
                    fs: d.file_system().to_string_lossy().to_string(),
                    removable: d.is_removable(),
                })
                .collect();
            // 根分区排最前
            snap.disks.sort_by_key(|d| (d.mount != "/", d.mount.clone()));
        }

        if let Some(nets) = &mut self.nets {
            nets.refresh(true);
            let (rx, tx) = self.net_totals();
            let elapsed = self.last_at.elapsed().as_secs_f64().max(0.05);
            snap.net_rx = ((rx.saturating_sub(self.last_rx)) as f64 / elapsed) as u64;
            snap.net_tx = ((tx.saturating_sub(self.last_tx)) as f64 / elapsed) as u64;
            snap.net_rx_total = rx;
            snap.net_tx_total = tx;
            self.last_rx = rx;
            self.last_tx = tx;
            self.last_at = Instant::now();
        }

        snap
    }
}

/// 人类可读的速率。
pub fn human_rate(bytes_per_sec: u64) -> String {
    let (v, u) = crate::core::split_size(bytes_per_sec);
    format!("{v} {u}/s")
}

/// 运行时长 → "3 天 4 小时"。
pub fn human_uptime(secs: u64) -> String {
    let d = secs / 86_400;
    let h = (secs % 86_400) / 3_600;
    let m = (secs % 3_600) / 60;
    if d > 0 {
        format!("{d} 天 {h} 小时")
    } else if h > 0 {
        format!("{h} 小时 {m} 分")
    } else {
        format!("{m} 分钟")
    }
}
