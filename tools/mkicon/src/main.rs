//! `mkicon <assets 資料夾> <預覽 PNG>`：產生 `tm.ico` 與預覽圖。
//! `.ico` 有 commit，只有改了 SVG 才需要重跑。

use std::error::Error;
use std::fs;
use std::path::Path;

use resvg::tiny_skia::{Color, Pixmap, PixmapPaint, Transform};
use resvg::usvg::{Options, Resolvers, Tree};

/// 規格要的尺寸。
const SIZES: [u32; 8] = [16, 20, 24, 32, 48, 64, 128, 256];
/// 這個尺寸以下用格線對齊的簡化版。
const SMALL_UP_TO: u32 = 24;

fn load(path: &Path) -> Result<Tree, Box<dyn Error>> {
    Ok(Tree::from_data(
        &fs::read(path)?,
        &Options::default(),
        &Resolvers::default(),
    )?)
}

fn render(tree: &Tree, size: u32) -> Result<Pixmap, Box<dyn Error>> {
    let mut pixmap = Pixmap::new(size, size).ok_or("尺寸不對")?;
    let scale = size as f32 / tree.size().width();
    resvg::render(
        tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

/// 32 位元 DIB（ICO 裡 256 以下的慣用格式）：BITMAPINFOHEADER、由下往上的 BGRA、AND 遮罩。
fn dib(pixmap: &Pixmap) -> Vec<u8> {
    let size = pixmap.width();
    let mask_stride = size.div_ceil(32) * 4;
    let mut out = Vec::new();
    for value in [40, size, size * 2] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    for value in [0, size * size * 4 + mask_stride * size, 0, 0, 0, 0] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    for y in (0..size).rev() {
        for x in 0..size {
            let c = pixmap.pixel(x, y).expect("在範圍內").demultiply();
            out.extend_from_slice(&[c.blue(), c.green(), c.red(), c.alpha()]);
        }
    }
    for y in (0..size).rev() {
        let mut row = vec![0u8; mask_stride as usize];
        for x in 0..size {
            if pixmap.pixel(x, y).expect("在範圍內").alpha() == 0 {
                row[(x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&row);
    }
    out
}

fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![0, 0, 1, 0];
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (size, data) in images {
        // 256 在目錄裡記成 0。
        let edge = (*size % 256) as u8;
        out.extend_from_slice(&[edge, edge, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += data.len();
    }
    for (_, data) in images {
        out.extend_from_slice(data);
    }
    out
}

/// 上半淺色、下半深色；上排原尺寸，下排把小尺寸放大 4 倍（不平滑）方便檢查像素。
fn preview(pixmaps: &[Pixmap]) -> Result<Pixmap, Box<dyn Error>> {
    const GAP: u32 = 24;
    const BAND: u32 = 256 + 24 * 4 + GAP * 3;
    let width = SIZES.iter().sum::<u32>() + GAP * (SIZES.len() as u32 + 1);
    let mut sheet = Pixmap::new(width, BAND * 2).ok_or("尺寸不對")?;
    for (band, background) in [(0, (243, 243, 243)), (1, (32, 32, 32))] {
        let mut back = Pixmap::new(width, BAND).ok_or("尺寸不對")?;
        back.fill(Color::from_rgba8(
            background.0,
            background.1,
            background.2,
            255,
        ));
        let top = (band * BAND) as i32;
        let paint = PixmapPaint::default();
        sheet.draw_pixmap(0, top, back.as_ref(), &paint, Transform::identity(), None);
        let mut x = GAP;
        for pixmap in pixmaps {
            let y = top + (GAP + 256 - pixmap.height()) as i32;
            sheet.draw_pixmap(
                x as i32,
                y,
                pixmap.as_ref(),
                &paint,
                Transform::identity(),
                None,
            );
            x += pixmap.width() + GAP;
        }
        let mut x = GAP;
        for pixmap in pixmaps.iter().filter(|p| p.width() <= SMALL_UP_TO) {
            let y = top + (GAP * 2 + 256) as i32;
            let big = Transform::from_row(4., 0., 0., 4., x as f32, y as f32);
            sheet.draw_pixmap(0, 0, pixmap.as_ref(), &paint, big, None);
            x += pixmap.width() * 4 + GAP;
        }
    }
    Ok(sheet)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [assets, preview_path] = args.as_slice() else {
        return Err("用法：mkicon <assets 資料夾> <預覽 PNG>".into());
    };
    let assets = Path::new(assets);
    let full = load(&assets.join("tm.svg"))?;
    let small = load(&assets.join("tm-small.svg"))?;
    let pixmaps = SIZES
        .iter()
        .map(|&size| render(if size <= SMALL_UP_TO { &small } else { &full }, size))
        .collect::<Result<Vec<_>, _>>()?;
    let mut images = Vec::new();
    for pixmap in &pixmaps {
        let data = if pixmap.width() == 256 {
            pixmap.encode_png()?
        } else {
            dib(pixmap)
        };
        images.push((pixmap.width(), data));
    }
    fs::write(assets.join("tm.ico"), ico(&images))?;
    fs::write(preview_path, preview(&pixmaps)?.encode_png()?)?;
    Ok(())
}
