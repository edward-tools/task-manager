//! 可能拿不到的值：有值、需要權限、不支援。不准用 0 代替拿不到。

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reading<T> {
    Value(T),
    NeedsAdmin,
    NeedsLocationPermission,
    Incomplete,
    TimedOut,
    /// 還在讀：畫面留空，不先猜原因。
    Loading,
    #[default]
    Unsupported,
}

/// 拿不到時畫面上的字。
pub const DASH: &str = "—";

impl<T> Reading<T> {
    pub fn get(&self) -> Option<&T> {
        match self {
            Self::Value(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_ref(&self) -> Reading<&T> {
        match self {
            Self::Value(value) => Reading::Value(value),
            Self::NeedsLocationPermission => Reading::NeedsLocationPermission,
            Self::Incomplete => Reading::Incomplete,
            Self::TimedOut => Reading::TimedOut,
            Self::Loading => Reading::Loading,
            Self::NeedsAdmin => Reading::NeedsAdmin,
            Self::Unsupported => Reading::Unsupported,
        }
    }

    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Reading<U> {
        match self {
            Self::Value(value) => Reading::Value(f(value)),
            Self::NeedsLocationPermission => Reading::NeedsLocationPermission,
            Self::Incomplete => Reading::Incomplete,
            Self::TimedOut => Reading::TimedOut,
            Self::Loading => Reading::Loading,
            Self::NeedsAdmin => Reading::NeedsAdmin,
            Self::Unsupported => Reading::Unsupported,
        }
    }

    /// 拿不到的原因。
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Self::Value(_) => None,
            Self::NeedsLocationPermission => Some(crate::t!(core::model::needs_location)),
            Self::Incomplete => Some(crate::t!(core::model::incomplete)),
            Self::TimedOut => Some(crate::t!(core::model::timed_out)),
            Self::Loading => Some(crate::t!(core::model::loading)),
            Self::NeedsAdmin => Some(crate::t!(core::model::needs_admin)),
            Self::Unsupported => Some(crate::t!(core::model::unsupported)),
        }
    }

    pub fn text(&self, format: impl FnOnce(&T) -> String) -> String {
        match self {
            Self::Value(value) => format(value),
            Self::Loading => String::new(),
            _ => DASH.to_owned(),
        }
    }
}

/// 合計已知值；有缺項時照樣顯示已知的合計，一個都讀不到才給原因。
pub fn sum(values: impl IntoIterator<Item = Reading<f64>>) -> Reading<f64> {
    sum_known(values)
}

/// 保留原本的數值型別；呼叫端應使用能容納合計的型別。
pub fn sum_known<T>(values: impl IntoIterator<Item = Reading<T>>) -> Reading<T>
where
    T: Default + std::ops::AddAssign,
{
    let mut total = None;
    let mut needs_admin = false;
    let mut loading = false;
    for value in values {
        match value {
            Reading::Value(value) => *total.get_or_insert_with(T::default) += value,
            Reading::NeedsAdmin => needs_admin = true,
            Reading::Loading => loading = true,
            Reading::Unsupported
            | Reading::NeedsLocationPermission
            | Reading::Incomplete
            | Reading::TimedOut => {}
        }
    }
    match total {
        Some(total) => Reading::Value(total),
        None if needs_admin => Reading::NeedsAdmin,
        None if loading => Reading::Loading,
        None => Reading::Unsupported,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_known_is_not_zero() {
        assert_eq!(sum([]), Reading::Unsupported);
        assert_eq!(
            sum([Reading::Unsupported, Reading::NeedsAdmin]),
            Reading::NeedsAdmin
        );
        assert_eq!(
            sum([
                Reading::Value(2.0),
                Reading::NeedsAdmin,
                Reading::Value(3.0)
            ]),
            Reading::Value(5.0)
        );
        assert_eq!(Reading::<u8>::NeedsAdmin.text(|v| v.to_string()), DASH);
        // 讀得到的剛好是 0，也是已知的合計。
        assert_eq!(
            sum([Reading::Value(0.0), Reading::NeedsAdmin]),
            Reading::Value(0.0)
        );
        assert_eq!(
            sum([Reading::Value(0.0), Reading::Unsupported]),
            Reading::Value(0.0)
        );
        assert_eq!(sum([Reading::Value(0.0); 2]), Reading::Value(0.0));
    }
}
