// Mole for Mac — Rust + egui 原生重制版
//
// 纯原生二进制，不依赖 Electron / WebView：启动快、常驻内存低。
// 所有扫描与删除都在后台线程执行，UI 线程只负责渲染。

mod app;
mod core;
mod platform;
mod theme;
mod ui;

use app::MoleApp;

fn main() -> eframe::Result<()> {
    // 先加载规则文件：清理目标与维护命令都来自它，
    // 替换 rules.json 即可跟上游，不必重新编译。
    core::rules::init();

    // `mole --dump-rules`：打印当前生效的规则来源与条数后退出。
    // 用于确认「只换规则文件」是否真的生效，不必打开界面。
    if std::env::args().any(|a| a == "--dump-rules") {
        let r = core::rules::get();
        println!("version:  {}", r.version);
        println!("source:   {}", core::rules::source());
        println!("clean:    {} 条", r.clean.len());
        println!("optimize: {} 条", r.optimize.len());
        println!("note:     {}", r.note);
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Mole")
            .with_inner_size([1040.0, 750.0])
            .with_min_inner_size([900.0, 600.0])
            // 内容铺满整个窗口（标题栏透明、只保留红绿灯），更接近原生质感
            .with_fullsize_content_view(true)
            .with_title_shown(false)
            .with_titlebar_shown(true)
            .with_transparent(false),
        ..Default::default()
    };

    eframe::run_native(
        "Mole",
        options,
        Box::new(|cc| Ok(Box::new(MoleApp::new(cc)))),
    )
}
