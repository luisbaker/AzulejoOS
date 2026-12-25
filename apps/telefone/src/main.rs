// SPDX-License-Identifier: MIT
use slint::ComponentHandle;

fn main() -> Result<(), slint::PlatformError> {
    azulejo::set_app_id("azulejo.telefone");
    azulejo_telefone::open(azulejo::Phone::start(azulejo::simulated()))?.run()
}
