pub(crate) fn bool_true_is_stricter(base: bool, requested: bool) -> bool {
    base || requested
}

pub(crate) fn bool_false_is_stricter(base: bool, requested: bool) -> bool {
    base && requested
}

pub(crate) fn keep_larger<T: Ord>(base: T, requested: T) -> T {
    requested.max(base)
}

pub(crate) fn keep_smaller<T: Ord>(base: T, requested: T) -> T {
    requested.min(base)
}
