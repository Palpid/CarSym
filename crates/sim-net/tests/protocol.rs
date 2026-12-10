use sim_net::protocol::{
    MAX_DATAGRAM, MAX_FRAME, MAX_MEMBERS, Message, ProtocolError, VERSION, VehicleState, decode,
    encode,
};

fn state() -> VehicleState {
    VehicleState {
        seq: 7,
        tick: 1234,
        position: [1.5, -2.5, 0.7],
        orientation: [0.0, 0.0, 0.0, 1.0],
        linear: [10.0, 0.5, 0.0],
        angular: [0.0, 0.0, 0.1],
        throttle: 1.0,
        brake: 0.0,
        steer: -1.0,
        gear: 1,
    }
}

fn samples() -> Vec<Message> {
    vec![
        Message::Hello { node: [1; 32] },
        Message::Welcome {
            session: 99,
            epoch: 3,
            coordinator: [2; 32],
            tick_hz: 60,
            shared_tick: 500,
            coordinator_time_us: 8_000_000,
            go_tick: 620,
            members: vec![[2; 32], [1; 32]],
        },
        Message::Ping { id: 5, sent_us: 42 },
        Message::Pong {
            id: 5,
            echo_us: 42,
            coordinator_time_us: 77,
            shared_tick: 9,
        },
        Message::CoordinatorChange {
            epoch: 4,
            coordinator: [3; 32],
        },
        Message::Impact {
            tick: 700,
            relative_speed: 12.5,
            normal: [1.0, 0.0],
        },
        Message::Bye,
        Message::State(state()),
    ]
}

#[test]
fn every_message_round_trips_within_its_bound() {
    for message in samples() {
        let bytes = encode(&message);
        let limit = match message {
            Message::State(_) => MAX_DATAGRAM,
            _ => MAX_FRAME,
        };
        assert!(bytes.len() <= limit, "{message:?}: {} bytes", bytes.len());
        assert_eq!(bytes[0], VERSION);
        assert_eq!(decode(&bytes).as_ref(), Ok(&message), "{message:?}");
    }
}

#[test]
fn a_state_is_compact() {
    let bytes = encode(&Message::State(state()));
    assert!(bytes.len() <= 96, "{} bytes", bytes.len());
}

#[test]
fn a_foreign_version_is_refused() {
    let mut bytes = encode(&Message::Bye);
    bytes[0] = VERSION + 1;
    assert_eq!(decode(&bytes), Err(ProtocolError::Version(VERSION + 1)));
}

#[test]
fn every_truncation_and_extension_is_refused() {
    for message in samples() {
        let bytes = encode(&message);
        for cut in 0..bytes.len() {
            assert!(decode(&bytes[..cut]).is_err(), "{message:?} cut at {cut}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(decode(&longer).is_err(), "{message:?} with a trailing byte");
    }
}

#[test]
fn non_finite_and_out_of_range_numbers_are_refused() {
    for bad in [f64::NAN, f64::INFINITY, 1.0e12] {
        let mut s = state();
        s.position[0] = bad;
        assert!(decode(&encode(&Message::State(s))).is_err(), "{bad}");
    }
    let mut s = state();
    s.linear[1] = f32::NAN;
    assert!(decode(&encode(&Message::State(s))).is_err());
    let mut s = state();
    s.orientation = [0.0, 0.0, 0.0, 0.0];
    assert!(decode(&encode(&Message::State(s))).is_err());
}

#[test]
fn pedals_are_quantised_and_clamped_by_the_encoder() {
    let mut s = state();
    s.throttle = 7.0;
    s.steer = 0.25;
    let Ok(Message::State(back)) = decode(&encode(&Message::State(s))) else {
        panic!("a state with an oversized pedal must still decode");
    };
    assert_eq!(back.throttle, 1.0);
    assert!((back.steer - 0.25).abs() < 1.0e-4);
}

#[test]
fn a_member_list_over_the_limit_is_refused() {
    let welcome = |members: usize| Message::Welcome {
        session: 1,
        epoch: 0,
        coordinator: [0; 32],
        tick_hz: 60,
        shared_tick: 0,
        coordinator_time_us: 0,
        go_tick: 0,
        members: vec![[9; 32]; members],
    };
    assert!(decode(&encode(&welcome(MAX_MEMBERS))).is_ok());
    assert!(decode(&encode(&welcome(MAX_MEMBERS + 1))).is_err());
}

#[test]
fn arbitrary_bytes_never_panic() {
    // A small xorshift keeps this deterministic without a dependency.
    let mut x = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for _ in 0..20_000 {
        let len = (next() % 200) as usize;
        let mut bytes: Vec<u8> = (0..len).map(|_| next() as u8).collect();
        if !bytes.is_empty() && next() % 2 == 0 {
            bytes[0] = VERSION;
        }
        if bytes.len() > 1 && next() % 2 == 0 {
            bytes[1] = (next() % 20) as u8;
        }
        let _ = decode(&bytes);
    }
}
