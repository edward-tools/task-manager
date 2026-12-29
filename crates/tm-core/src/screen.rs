//! 視窗要落在看得到的地方（螢幕拔掉、解析度變小之後）。

/// 螢幕座標的矩形。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    fn contains(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }

    fn overlap(&self, other: &Rect) -> i64 {
        let width = (self.x + self.width).min(other.x + other.width) - self.x.max(other.x);
        let height = (self.y + self.height).min(other.y + other.height) - self.y.max(other.y);
        i64::from(width.max(0)) * i64::from(height.max(0))
    }
}

/// `screens` 是各螢幕的工作區，第一個是主螢幕。四個角都看得到就不動（跨螢幕擺也算）；
/// 不然搬進重疊最多的那一個（完全不重疊就主螢幕），比螢幕大就縮小。
pub fn keep_visible(window: Rect, screens: &[Rect]) -> Rect {
    let Some(primary) = screens.first() else {
        return window;
    };
    let (right, bottom) = (window.x + window.width - 1, window.y + window.height - 1);
    let seen = [
        (window.x, window.y),
        (right, window.y),
        (window.x, bottom),
        (right, bottom),
    ]
    .iter()
    .all(|&(x, y)| screens.iter().any(|s| s.contains(x, y)));
    if seen {
        return window;
    }
    let mut target = primary;
    let mut best = 0;
    for screen in screens {
        let overlap = window.overlap(screen);
        if overlap > best {
            (target, best) = (screen, overlap);
        }
    }
    let width = window.width.min(target.width);
    let height = window.height.min(target.height);
    Rect {
        x: window.x.clamp(target.x, target.x + target.width - width),
        y: window.y.clamp(target.y, target.y + target.height - height),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    const MAIN: Rect = rect(0, 0, 1920, 1040);
    const LEFT: Rect = rect(-1280, 0, 1280, 1000);

    #[test]
    fn visible_windows_are_left_alone() {
        for window in [rect(100, 100, 300, 200), rect(-150, 100, 300, 200)] {
            assert_eq!(keep_visible(window, &[MAIN, LEFT]), window);
        }
        assert_eq!(
            keep_visible(rect(9, 9, 1, 1), &[]),
            rect(9, 9, 1, 1),
            "查不到螢幕就不動"
        );
    }

    #[test]
    fn an_unplugged_screen_brings_the_window_back() {
        let window = rect(-1000, 300, 300, 200);
        assert_eq!(keep_visible(window, &[MAIN]), rect(0, 300, 300, 200));
        let window = rect(5000, 5000, 300, 200);
        assert_eq!(keep_visible(window, &[MAIN]), rect(1620, 840, 300, 200));
    }

    #[test]
    fn a_smaller_resolution_shrinks_and_moves_it_inside() {
        let small = rect(0, 0, 800, 560);
        let window = rect(1500, 700, 900, 300);
        assert_eq!(keep_visible(window, &[small]), rect(0, 260, 800, 300));
    }
}
