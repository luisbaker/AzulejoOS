// SPDX-License-Identifier: MIT
use slint::ComponentHandle;

fn main() -> Result<(), slint::PlatformError> {
    azulejo::set_app_id("azulejo.weather");
    azulejo_weather::open()?.run()
}
