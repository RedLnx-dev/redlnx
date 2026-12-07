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
use std::sync::Arc;

fn header(photo: &str, generation: u64, full_res: bool, max_dim: u32) -> FrameEnvelopeHeader {
    FrameEnvelopeHeader {
        photo_id: photo.to_string(),
        generation,
        full_res,
        max_dim,
        routing_reason: "baseline".to_string(),
        nr_pending: false,
        provisional: false,
    }
}

type Delivered = Arc<Mutex<Vec<Vec<u8>>>>;

fn collector() -> (Delivered, Channel<InvokeResponseBody>) {
    let received = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
    let collected = received.clone();
    let channel = Channel::new(move |body| {
        let InvokeResponseBody::Raw(bytes) = body else {
            panic!("frame channel received a JSON body");
        };
        collected.lock().unwrap().push(bytes);
        Ok(())
    });
    (received, channel)
}

fn delivery(subscription: u64, index: u64) -> FrameDelivery {
    FrameDelivery {
        subscription,
        index,
    }
}

fn body_of(generation: u64) -> Vec<u8> {
    vec![generation as u8; 32 + generation as usize]
}

fn wire(photo: &str, generation: u64) -> Vec<u8> {
    encode_frame_envelope(&header(photo, generation, false, 640), &body_of(generation))
        .expect("encode")
}
#[test]
fn an_ack_from_a_replaced_subscription_never_frees_the_live_frame() {
    let sink = FrameSink::default();
    let (first_received, first_channel) = collector();
    let first = sink.register(first_channel).expect("register").id;

    sink.send_frame(&header("/a.RAF", 1, false, 640), &body_of(1))
        .expect("send A1");

    let (second_received, second_channel) = collector();
    let second = sink.register(second_channel).expect("register").id;
    assert_ne!(second, first, "every register issues a new subscription");

    sink.send_frame(&header("/b.RAF", 1, false, 640), &body_of(1))
        .expect("send B1");

    assert_eq!(
        sink.ack(delivery(first, 1)).expect("late ack of A1"),
        FrameAck::Stale
    );
    assert_eq!(
        sink.counters().in_flight,
        Some(1),
        "B1 is still the body the webview owes an ack for"
    );

    assert_eq!(
        sink.send_frame(&header("/b.RAF", 2, false, 640), &body_of(2))
            .expect("send B2"),
        FrameSend::Coalesced
    );
    assert_eq!(*second_received.lock().unwrap(), vec![wire("/b.RAF", 1)]);

    assert_eq!(
        sink.ack(delivery(second, 1)).expect("ack of B1"),
        FrameAck::SentPending
    );
    assert_eq!(
        *second_received.lock().unwrap(),
        vec![wire("/b.RAF", 1), wire("/b.RAF", 2)]
    );

    assert_eq!(
        sink.ack(delivery(second, 1)).expect("repeated ack of B1"),
        FrameAck::Stale
    );
    assert_eq!(
        sink.counters().in_flight,
        Some(2),
        "the repeated ack must not free B2"
    );

    assert_eq!(
        sink.ack(delivery(second, 2)).expect("ack of B2"),
        FrameAck::Idle
    );
    assert_eq!(sink.counters().in_flight, None);
    assert_eq!(
        *first_received.lock().unwrap(),
        vec![wire("/a.RAF", 1)],
        "the replaced channel received nothing after the reload"
    );
}
