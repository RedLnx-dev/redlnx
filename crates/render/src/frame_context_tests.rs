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

#[test]
fn oriented_native_transposes_the_portrait_tags() {
    let frame = FrameContext::full_frame(Some((6000, 4000)), (6000, 4000));
    assert_eq!(frame.oriented_native(None), Some((6000, 4000)));
    assert_eq!(frame.oriented_native(Some(1)), Some((6000, 4000)));
    for tag in [5, 6, 7, 8] {
        assert_eq!(
            frame.oriented_native(Some(tag)),
            Some((4000, 6000)),
            "EXIF {tag} must transpose the native pair"
        );
    }
}

/// A region that does not fit is refused whole: no clamping, no zero-sized
/// buffer, no wrapped end. These are the shapes a viewport demand can hand
/// over during a pan or a resize.
#[test]
fn regions_outside_the_canvas_are_refused_whole() {
    let canvas = (640, 427);
    assert_eq!(
        FrameRegion::new(1, 0, 640, 10).validated(canvas),
        Err(RegionError::OutsideCanvas)
    );
    assert_eq!(
        FrameRegion::new(0, 0, 0, 10).validated(canvas),
        Err(RegionError::ZeroExtent)
    );
    assert_eq!(
        FrameRegion::new(u32::MAX, 0, 2, 10).validated(canvas),
        Err(RegionError::Overflow)
    );
    assert_eq!(
        FrameRegion::full((0, 0)).validated((0, 0)),
        Err(RegionError::EmptyCanvas)
    );
    let frame = FrameContext::full_frame(Some((6000, 4000)), canvas);
    assert_eq!(
        frame.with_region(FrameRegion::new(600, 0, 41, 10)).err(),
        Some(RegionError::OutsideCanvas)
    );
    assert!(
        frame.with_region(FrameRegion::new(600, 0, 40, 10)).is_ok(),
        "a rectangle ending exactly on the edge is inside"
    );
}
