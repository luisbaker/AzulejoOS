// SPDX-License-Identifier: MIT
use slint::ComponentHandle;

fn main() -> Result<(), slint::PlatformError> {
    azulejo::set_app_id("azulejo.phone");
    azulejo_phone::open(azulejo::Phone::start(azulejo::simulated()))?.run()
}
