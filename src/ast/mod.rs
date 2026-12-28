pub mod typed;
pub mod untyped;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EffectKind {
    Fn,
    Ctl,
}
