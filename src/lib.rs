//! Пример аддона physblock: каждый файл — один блок и одна сторона API.
//! Описание — `docs/addons/README.md` в проекте physblock.

mod motor;
mod sifter;
mod sweeper;

use mod_api::{self, Hooks, Registrar, RegistrationContext};

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        motor::register(r);
        sifter::register(r);
        sweeper::register();
    }
}
