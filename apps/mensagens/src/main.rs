// SPDX-License-Identifier: MIT
use slint::ComponentHandle;

fn main() -> Result<(), slint::PlatformError> {
    azulejo::set_app_id("azulejo.mensagens");
    azulejo_mensagens::open(azulejo::Phone::start(azulejo::simulated()))?.run()
}
