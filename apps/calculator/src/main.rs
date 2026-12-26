// SPDX-License-Identifier: MIT
use slint::ComponentHandle;

fn main() -> Result<(), slint::PlatformError> {
    azulejo::set_app_id("azulejo.calculator");
    azulejo_calculator::open()?.run()
}
