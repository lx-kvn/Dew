//! 用法：roundicon <圖示 PNG> <輸出 PNG>。輸出安裝畫面使用的圓角圖示。
fn main() {
    let a: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    let png = builder::icon_png(std::path::Path::new("."), "", &builder::IconSource::Png(a[0].clone()), true);
    std::fs::write(&a[1], png.unwrap().unwrap()).unwrap();
}
