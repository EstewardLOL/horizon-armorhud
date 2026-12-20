use mod_api::Hooks;

#[derive(Default)]
struct ArmorHudMod;

#[mod_api::horizon_mod]
impl Hooks for ArmorHudMod {}
