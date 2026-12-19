//! Icons for the tray menu. The line icons are stored once, as white shapes
//! on a transparent background, and get their color here: white on dark
//! menus, dark grey on light ones. The pixel parrot keeps its own colors.
//!
//! The system draws the icon of a disabled item in grey itself, the parrot
//! on the menu's title row included. Windows offers no way around that
//! short of drawing the item ourselves, which takes the whole menu back to
//! the old unthemed look.
//!
//! Every icon comes at 16 px and 32 px (`resources/menu`). Sizes in between,
//! for display scales such as 150%, are scaled down from the 32 px file.

use tauri::image::Image;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuIcon {
    Parrot,
    Play,
    Clipboard,
    Repeat,
    Pause,
    Stop,
    Gauge,
    Languages,
    User,
    Chip,
    Gear,
    Power,
}

/// Icon height at 100% display scale. The files are this tall and twice it.
pub const BASE_HEIGHT: u32 = 16;

const ON_DARK_MENU: [u8; 3] = [0xff, 0xff, 0xff];
const ON_LIGHT_MENU: [u8; 3] = [0x26, 0x26, 0x26];

macro_rules! files {
    ($name:literal) => {
        (
            include_bytes!(concat!("../resources/menu/", $name, "_16.png")).as_slice(),
            include_bytes!(concat!("../resources/menu/", $name, "_32.png")).as_slice(),
        )
    };
}

impl MenuIcon {
    /// The icon's PNG files: 16 px tall and 32 px tall.
    fn files(self) -> (&'static [u8], &'static [u8]) {
        match self {
            MenuIcon::Parrot => files!("parrot"),
            MenuIcon::Play => files!("play"),
            MenuIcon::Clipboard => files!("clipboard"),
            MenuIcon::Repeat => files!("repeat"),
            MenuIcon::Pause => files!("pause"),
            MenuIcon::Stop => files!("stop"),
            MenuIcon::Gauge => files!("gauge"),
            MenuIcon::Languages => files!("languages"),
            MenuIcon::User => files!("user"),
            MenuIcon::Chip => files!("chip"),
            MenuIcon::Gear => files!("gear"),
            MenuIcon::Power => files!("power"),
        }
    }

    /// Line icons take the menu's text color; the parrot has its own.
    fn is_line(self) -> bool {
        self != MenuIcon::Parrot
    }
}

/// An image as RGBA bytes with straight (not premultiplied) alpha.
#[derive(Clone, Debug, PartialEq)]
pub struct Pixels {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The icon height for a display scale: 16 px at 100%, 24 px at 150%, and
/// 32 px from 200% up.
pub fn height_for_scale(scale: f64) -> u32 {
    ((f64::from(BASE_HEIGHT) * scale).round() as u32).clamp(BASE_HEIGHT, 2 * BASE_HEIGHT)
}

/// Draws `icon` `height` px tall for a dark or light menu. `None` if the
/// icon's file can't be read.
pub fn render(icon: MenuIcon, height: u32, dark_menu: bool) -> Option<Pixels> {
    let (small, large) = icon.files();
    let mut pixels = if height <= BASE_HEIGHT {
        decode(small)?
    } else {
        let large = decode(large)?;
        if height >= large.height {
            large
        } else {
            let width = (large.width * height + large.height / 2) / large.height;
            resize(&large, width, height)
        }
    };
    if icon.is_line() {
        let color = if dark_menu {
            ON_DARK_MENU
        } else {
            ON_LIGHT_MENU
        };
        for pixel in pixels.rgba.as_chunks_mut::<4>().0 {
            pixel[..3].copy_from_slice(&color);
        }
    }
    Some(pixels)
}

fn decode(png: &[u8]) -> Option<Pixels> {
    let image = Image::from_bytes(png).ok()?;
    Some(Pixels {
        rgba: image.rgba().to_vec(),
        width: image.width(),
        height: image.height(),
    })
}

/// Scales `source` down to `width` x `height`. Each new pixel is the average
/// of the area it covers, weighted by alpha so transparent pixels don't
/// darken the edges.
fn resize(source: &Pixels, width: u32, height: u32) -> Pixels {
    let x_step = source.width as f32 / width as f32;
    let y_step = source.height as f32 / height as f32;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let (top, bottom) = (y as f32 * y_step, (y + 1) as f32 * y_step);
        for x in 0..width {
            let (left, right) = (x as f32 * x_step, (x + 1) as f32 * x_step);
            let mut color = [0f32; 3];
            let mut alpha = 0f32;
            let mut area = 0f32;
            for row in top.floor() as u32..(bottom.ceil() as u32).min(source.height) {
                let rows = (bottom.min(row as f32 + 1.0) - top.max(row as f32)).max(0.0);
                for column in left.floor() as u32..(right.ceil() as u32).min(source.width) {
                    let columns =
                        (right.min(column as f32 + 1.0) - left.max(column as f32)).max(0.0);
                    let covered = rows * columns;
                    let at = ((row * source.width + column) * 4) as usize;
                    let weight = f32::from(source.rgba[at + 3]) * covered;
                    for (sum, value) in color.iter_mut().zip(&source.rgba[at..at + 3]) {
                        *sum += f32::from(*value) * weight;
                    }
                    alpha += weight;
                    area += covered;
                }
            }
            if alpha > 0.0 {
                rgba.extend(color.map(|sum| (sum / alpha).round() as u8));
                rgba.push((alpha / area).round() as u8);
            } else {
                rgba.extend([0, 0, 0, 0]);
            }
        }
    }
    Pixels {
        rgba,
        width,
        height,
    }
}

/// Windows menus draw an item's bitmap at its pixel size, and Tauri's menu
/// library always makes that 16 x 16. Setting the bitmaps here instead keeps
/// the icons sharp, and the right size, on displays scaled above 100%.
#[cfg(windows)]
pub mod native {
    use super::Pixels;
    use std::ffi::c_void;
    use windows::Win32::Graphics::Gdi::{
        CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        HBITMAP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        SetMenuInfo, SetMenuItemInfoW, HMENU, MENUINFO, MENUITEMINFOW, MIIM_BITMAP, MIM_STYLE,
        MNS_CHECKORBMP,
    };

    /// A bitmap a menu item shows. Deleted when dropped, so it must outlive
    /// its place in the menu.
    pub struct MenuBitmap(HBITMAP);

    // SAFETY: a bitmap handle isn't tied to the thread that made it.
    unsafe impl Send for MenuBitmap {}

    impl Drop for MenuBitmap {
        fn drop(&mut self) {
            // SAFETY: the handle came from CreateDIBSection and is deleted once.
            unsafe {
                let _ = DeleteObject(self.0.into());
            }
        }
    }

    /// Makes a 32-bit bitmap with premultiplied alpha, the format menus blend.
    pub fn create_bitmap(pixels: &Pixels) -> Option<MenuBitmap> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: pixels.width as i32,
                // Negative: rows run top to bottom, like `Pixels`.
                biHeight: -(pixels.height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: `info` describes a 32-bit bitmap and `bits` receives its memory.
        let bitmap =
            unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
        let bitmap = MenuBitmap(bitmap);
        if bits.is_null() {
            return None;
        }
        // SAFETY: the bitmap owns width * height * 4 bytes at `bits`, which is
        // the length of `pixels.rgba`.
        let target =
            unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), pixels.rgba.len()) };
        let target = target.as_chunks_mut::<4>().0;
        for (bgra, rgba) in target.iter_mut().zip(pixels.rgba.as_chunks::<4>().0) {
            let alpha = u32::from(rgba[3]);
            let premultiplied = |value: u8| ((u32::from(value) * alpha + 127) / 255) as u8;
            *bgra = [
                premultiplied(rgba[2]),
                premultiplied(rgba[1]),
                premultiplied(rgba[0]),
                rgba[3],
            ];
        }
        Some(bitmap)
    }

    /// Shows `bitmap` on the item at `position` of the popup menu `menu`.
    pub fn set_item_bitmap(menu: isize, position: u32, bitmap: &MenuBitmap) {
        let info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_BITMAP,
            hbmpItem: bitmap.0,
            ..Default::default()
        };
        // SAFETY: `menu` is a live menu handle and `info` outlives the call.
        unsafe {
            let _ = SetMenuItemInfoW(HMENU(menu as *mut c_void), position, true, &info);
        }
    }

    /// Puts icons in the check mark column instead of a column of their own,
    /// for a menu whose items have icons but no check marks.
    pub fn share_check_column(menu: isize) {
        let info = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_STYLE,
            dwStyle: MNS_CHECKORBMP,
            ..Default::default()
        };
        // SAFETY: `menu` is a live menu handle and `info` outlives the call.
        unsafe {
            let _ = SetMenuInfo(HMENU(menu as *mut c_void), &info);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [MenuIcon; 12] = [
        MenuIcon::Parrot,
        MenuIcon::Play,
        MenuIcon::Clipboard,
        MenuIcon::Repeat,
        MenuIcon::Pause,
        MenuIcon::Stop,
        MenuIcon::Gauge,
        MenuIcon::Languages,
        MenuIcon::User,
        MenuIcon::Chip,
        MenuIcon::Gear,
        MenuIcon::Power,
    ];

    fn visible(pixels: &Pixels) -> impl Iterator<Item = &[u8; 4]> {
        pixels.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 0)
    }

    #[test]
    fn every_icon_has_both_sizes() {
        for icon in ALL {
            // The parrot is 18 x 16; the line icons are square.
            let width = if icon == MenuIcon::Parrot { 18 } else { 16 };
            for scale in [1, 2] {
                let pixels = render(icon, 16 * scale, true).expect("icon file");
                assert_eq!(
                    (pixels.width, pixels.height),
                    (width * scale, 16 * scale),
                    "{icon:?}"
                );
                assert!(visible(&pixels).count() > 20, "{icon:?} is empty");
            }
        }
    }

    #[test]
    fn line_icons_take_the_menu_color() {
        for icon in ALL.into_iter().filter(|icon| icon.is_line()) {
            let on_dark = render(icon, 16, true).unwrap();
            assert!(visible(&on_dark).all(|pixel| pixel[..3] == ON_DARK_MENU));
            let on_light = render(icon, 16, false).unwrap();
            assert!(visible(&on_light).all(|pixel| pixel[..3] == ON_LIGHT_MENU));
        }
    }

    #[test]
    fn the_parrot_keeps_its_colors_on_both_themes() {
        let on_dark = render(MenuIcon::Parrot, 16, true).unwrap();
        let on_light = render(MenuIcon::Parrot, 16, false).unwrap();
        assert_eq!(on_dark, on_light);
        // Its green body, and the white of its eye.
        assert!(visible(&on_dark).any(|pixel| *pixel == [0x86, 0xd1, 0x58, 0xff]));
        assert!(visible(&on_dark).any(|pixel| *pixel == [0xff, 0xff, 0xff, 0xff]));
    }

    #[test]
    fn icon_height_follows_the_display_scale() {
        assert_eq!(height_for_scale(1.0), 16);
        assert_eq!(height_for_scale(1.25), 20);
        assert_eq!(height_for_scale(1.5), 24);
        assert_eq!(height_for_scale(2.0), 32);
        assert_eq!(height_for_scale(3.0), 32);
        assert_eq!(height_for_scale(0.5), 16);
    }

    #[test]
    fn in_between_sizes_are_scaled_from_the_large_file() {
        let gear = render(MenuIcon::Gear, 24, true).unwrap();
        assert_eq!((gear.width, gear.height), (24, 24));
        assert!(visible(&gear).all(|pixel| pixel[..3] == ON_DARK_MENU));
        let parrot = render(MenuIcon::Parrot, 24, true).unwrap();
        assert_eq!((parrot.width, parrot.height), (27, 24));
    }

    #[test]
    fn resizing_averages_the_covered_area() {
        // Left half opaque red, right half transparent.
        let mut rgba = Vec::new();
        for _ in 0..4 {
            rgba.extend([255, 0, 0, 255, 255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
        }
        let source = Pixels {
            rgba,
            width: 4,
            height: 4,
        };
        let half = resize(&source, 2, 2);
        assert_eq!(
            half.rgba,
            [255, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 255, 0, 0, 0, 0]
        );
        // One pixel for the whole image: still pure red, half as opaque.
        let one = resize(&source, 1, 1);
        assert_eq!(one.rgba, [255, 0, 0, 128]);
    }
}
