// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

use super::*;

const GB: u64 = 1 << 30;

fn card(os: Os, vendor: Vendor, cc: Option<(u32, u32)>, vram_gb: u64) -> Machine {
    Machine {
        os,
        gpu: Some(Gpu {
            vendor,
            compute_capability: cc,
            nvidia_driver: (vendor == Vendor::Nvidia).then_some(CUDA_MIN_DRIVER_BRANCH),
            amd_rdna3: vendor == Vendor::Amd,
            rocm_device: vendor == Vendor::Amd,
            vram: vram_gb * GB,
            unified: false,
        }),
        ram: 32 * GB,
    }
}

fn shared(os: Os, vendor: Vendor, ram_gb: u64) -> Machine {
    Machine {
        os,
        gpu: Some(Gpu {
            vendor,
            compute_capability: None,
            nvidia_driver: None,
            amd_rdna3: vendor == Vendor::Amd,
            rocm_device: vendor == Vendor::Amd,
            vram: 0,
            unified: true,
        }),
        ram: ram_gb * GB,
    }
}

fn cpu_only(ram_gb: u64) -> Machine {
    Machine {
        os: Os::Windows,
        gpu: None,
        ram: ram_gb * GB,
    }
}

/// Subject, hair, click, sky, depth, faces, upright, NR: the offered ids of
/// each family, comma-joined.
fn row(machine: Machine) -> (Engine, [String; 8]) {
    let engine = engine(&machine);
    let offer = offer(&machine, engine);
    let families: Vec<String> = offer
        .families
        .iter()
        .filter(|family| !matches!(family.family, Family::SubjectEdge | Family::SkyEdge))
        .map(|family| family.models.join(","))
        .collect();
    (engine, families.try_into().expect("eight families"))
}

const ADA: Option<(u32, u32)> = Some((8, 9));
const SMALL: [&str; 3] = ["depth-anything-v2-small", "face-parts-resnet18", "geocalib"];
/// The face recognizer beside the parser on every GPU engine, not on the CPU.
const FACES_GPU: &str = "face-parts-resnet18,arcface-r50";
const NR: &str = "treenet,ansel,rawnind";
const ZIM: &str = "zim-vitb";

fn expect(machine: Machine, engine: Engine, offered: [&str; 5]) {
    let [subject, hair, click, sky, nr] = offered;
    let (got_engine, got) = row(machine);
    assert_eq!(got_engine, engine, "{machine:?}");
    let faces = if engine == Engine::Cpu {
        SMALL[1]
    } else {
        FACES_GPU
    };
    let want = [subject, hair, click, sky, SMALL[0], faces, SMALL[2], nr];
    assert_eq!(got, want.map(str::to_string), "{machine:?}");
}

#[test]
fn every_row_of_the_offer_table() {
    use Engine::*;
    use Os::*;
    use Vendor::*;
    let sam = "efficient-sam";
    let rvm = "rvm";
    let dynamic = "birefnet-dynamic-512";
    let lite512 = "birefnet-lite-512";

    // CUDA.
    expect(
        card(Windows, Nvidia, ADA, 4),
        Cuda,
        [rvm, "", sam, "", "rawnind"],
    );
    expect(
        card(Windows, Nvidia, ADA, 6),
        Cuda,
        [dynamic, "", sam, "", "treenet,rawnind"],
    );
    expect(
        card(Windows, Nvidia, ADA, 8),
        Cuda,
        [
            "birefnet-lite",
            "birefnet-matting",
            "zim-vitb",
            "upernet-sky",
            NR,
        ],
    );
    for vram in [10, 12, 16] {
        expect(
            card(Windows, Nvidia, ADA, vram),
            Cuda,
            [
                "birefnet-general",
                "birefnet-matting",
                ZIM,
                "upernet-sky",
                NR,
            ],
        );
    }

    // DirectML.
    expect(
        card(Windows, Amd, None, 4),
        DirectMl,
        [rvm, "", sam, "", "treenet,rawnind"],
    );
    expect(
        card(Windows, Amd, None, 6),
        DirectMl,
        [dynamic, "", "zim-vitb", "", "treenet,rawnind"],
    );
    expect(
        card(Windows, Amd, None, 8),
        DirectMl,
        [dynamic, "", "zim-vitb", "upernet-sky", NR],
    );
    expect(
        card(Windows, Amd, None, 10),
        DirectMl,
        ["birefnet-lite", "birefnet-matting", ZIM, "upernet-sky", NR],
    );
    expect(
        card(Windows, Amd, None, 12),
        DirectMl,
        [
            "birefnet-general",
            "birefnet-matting",
            ZIM,
            "upernet-sky",
            NR,
        ],
    );

    // WebGPU.
    expect(
        card(Linux, Amd, None, 4),
        WebGpu,
        [rvm, "", sam, "", "treenet,rawnind"],
    );
    expect(
        card(Linux, Amd, None, 6),
        WebGpu,
        [rvm, "vitmatte-small", sam, "", NR],
    );
    for vram in [8, 10] {
        expect(
            card(Linux, Amd, None, vram),
            WebGpu,
            [lite512, "vitmatte-small", "zim-vitb", "upernet-sky", NR],
        );
    }
    expect(
        card(Linux, Amd, None, 12),
        WebGpu,
        [
            "birefnet-general",
            "birefnet-matting",
            "zim-vitb",
            "upernet-sky",
            NR,
        ],
    );

    // Unified memory: the 4 GB row, the 12 GB row, everything.
    expect(
        shared(Windows, Intel, 8),
        DirectMl,
        [rvm, "", sam, "", "treenet,rawnind"],
    );
    for ram in [16, 32] {
        expect(
            shared(Windows, Intel, ram),
            DirectMl,
            [
                "birefnet-general",
                "birefnet-matting",
                ZIM,
                "upernet-sky",
                NR,
            ],
        );
    }

    // CPU only: no hair, sky, ZIM or AI NR; Lite at 512 from 8 GB.
    expect(cpu_only(8), Cpu, [lite512, "", sam, "", ""]);
    expect(cpu_only(16), Cpu, [lite512, "", sam, "", ""]);
}

#[test]
fn engine_by_system_and_card() {
    let pascal = Some(nvidia_compute_capability(0x1c03)); // GTX 1060 6GB
    let turing = Some(nvidia_compute_capability(0x2184)); // GTX 1660
    assert_eq!(pascal, Some((6, 1)));
    assert_eq!(turing, Some((7, 5)));
    let rtx_4070 = Some(nvidia_compute_capability(0x2786));
    for (os, cc, want) in [
        (Os::Windows, pascal, Engine::DirectMl),
        (Os::Linux, pascal, Engine::WebGpu),
        (Os::Windows, turing, Engine::Cuda),
        (Os::Linux, rtx_4070, Engine::Cuda),
    ] {
        assert_eq!(
            engine(&card(os, Vendor::Nvidia, cc, 6)),
            want,
            "{os:?} {cc:?}"
        );
    }
    assert_eq!(
        engine(&card(Os::Windows, Vendor::Amd, None, 3)),
        Engine::DirectMl
    );
    assert_eq!(engine(&shared(Os::MacOs, Vendor::Apple, 8)), Engine::CoreMl);
    assert_eq!(engine(&cpu_only(8)), Engine::Cpu);
}

#[test]
fn macos_keeps_every_model() {
    let mac = shared(Os::MacOs, Vendor::Apple, 16);
    let mac_offer = offer(&mac, engine(&mac));
    assert!(
        mac_offer
            .families
            .iter()
            .all(|family| !family.models.is_empty())
    );
}

#[test]
fn a_family_left_out_says_what_it_needs() {
    let machine = card(Os::Windows, Vendor::Nvidia, ADA, 4);
    let cuda = offer(&machine, Engine::Cuda);
    let sky = &cuda.families[Family::Sky as usize];
    assert!(sky.models.is_empty());
    assert!(sky.need.is_some_and(|need| need > cuda.space));
    let cpu = offer(&cpu_only(8), Engine::Cpu);
    assert_eq!(cpu.families[Family::Sky as usize].need, None);
}
