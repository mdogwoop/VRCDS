//! VRCDS 实际使用的开源项目与完整许可证文本（用于 07b 开源许可证阅读器）

#![cfg(target_os = "horizon")]

pub struct LicenseEntry {
    pub name: &'static str,
    pub license: &'static str,
    pub text: &'static str,
}

pub const OPEN_SOURCE_LICENSES: &[LicenseEntry] = &[
    LicenseEntry {
        name: "VRCDS",
        license: "GNU GPLv3",
        text: include_str!("../../../LICENSE"),
    },
    LicenseEntry {
        name: "libctru / citro2d / citro3d",
        license: "zlib License",
        text: "devkitPro libctru, citro2d & citro3d\n\n\
This software is provided 'as-is', without any express or implied \
warranty. In no event will the authors be held liable for any damages \
arising from the use of this software.\n\n\
Permission is granted to anyone to use this software for any purpose, \
including commercial applications, and to alter it and redistribute it \
freely, subject to the following restrictions:\n\n\
1. The origin of this software must not be misrepresented; you must \
not claim that you wrote the original software. If you use this \
software in a product, an acknowledgment in the product documentation \
would be appreciated but is not required.\n\n\
2. Altered source versions must be plainly marked as such, and must \
not be misrepresented as being the original software.\n\n\
3. This notice may not be removed or altered from any source distribution.",
    },
    LicenseEntry {
        name: "ctru-rs",
        license: "zlib / MIT",
        text: "ctru-rs - Rust bindings for Nintendo 3DS (libctru)\n\n\
Copyright (c) ctru-rs Contributors\n\n\
Licensed under the Zlib License or MIT License.\n\n\
This software is provided 'as-is', without any express or implied \
warranty. In no event will the authors be held liable for any damages \
arising from the use of this software.\n\n\
Permission is granted to anyone to use this software for any purpose, \
including commercial applications, and to alter it and redistribute it \
freely, subject to the restrictions of the Zlib License.",
    },
    LicenseEntry {
        name: "libcurl",
        license: "curl License",
        text: "COPYRIGHT AND PERMISSION NOTICE\n\n\
Copyright (c) 1996 - 2026, Daniel Stenberg, <daniel@haxx.se>, and \
many contributors, see the THANKS file.\n\n\
All rights reserved.\n\n\
Permission to use, copy, modify, and distribute this software for any \
purpose with or without fee is hereby granted, provided that the above \
copyright notice and this permission notice appear in all copies.\n\n\
THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, \
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF \
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT \
OF THIRD PARTY RIGHTS. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT \
HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER \
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR \
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE \
SOFTWARE.",
    },
    LicenseEntry {
        name: "mbedTLS",
        license: "Apache-2.0",
        text: "Mbed TLS\n\
Copyright The Mbed TLS Contributors\n\n\
Licensed under the Apache License, Version 2.0 (the \"License\"); \
you may not use this file except in compliance with the License. \
You may obtain a copy of the License at:\n\
http://www.apache.org/licenses/LICENSE-2.0\n\n\
Unless required by applicable law or agreed to in writing, software \
distributed under the License is distributed on an \"AS IS\" BASIS, \
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied. \
See the License for the specific language governing permissions and \
limitations under the License.",
    },
    LicenseEntry {
        name: "zlib / serde / png / qrcode",
        license: "MIT / Apache-2.0",
        text: "Third-Party Rust Crates & zlib\n\
(zlib, serde, serde_json, png, miniz_oxide, qrcode, compact_str)\n\n\
MIT License\n\n\
Permission is hereby granted, free of charge, to any person obtaining \
a copy of this software and associated documentation files (the \
\"Software\"), to deal in the Software without restriction, including \
without limitation the rights to use, copy, modify, merge, publish, \
distribute, sublicense, and/or sell copies of the Software, and to \
permit persons to whom the Software is furnished to do so, subject to \
the following conditions:\n\n\
The above copyright notice and this permission notice shall be included \
in all copies or substantial portions of the Software.\n\n\
THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, \
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF \
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.",
    },
    LicenseEntry {
        name: "Banner Music",
        license: "Melody Loops",
        text: "3DS HOME Menu Banner Audio\n\n\
Track: Passing Through\n\
Author: Erick McNerney\n\
Source: Melody Loops (https://www.melodyloops.com/tracks/passing-through/)\n\
License: Melody Loops Royalty-Free End User License Agreement\n\n\
NOTICE (EXCLUDED FROM GNU GPLv3):\n\
This banner audio asset is licensed under a separate commercial \
royalty-free license and is NOT covered by the GNU GPLv3 license of \
VRCDS source code.\n\n\
It is included solely as part of the compiled VRCDS application \
package and may NOT be extracted, resold, or redistributed \
standalone.",
    },
];
