// SPDX-License-Identifier: MIT
use slint::ComponentHandle;

fn main() -> Result<(), slint::PlatformError> {
    azulejo::set_app_id("azulejo.fotos");
    azulejo_fotos::open(azulejo::asked())?.run()
}
