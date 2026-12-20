//! M0.2 spike: set per-stream mute and channel volumes through the `pipewire` crate and read back.
//! Run a test stream first: pw-cat -p tone.wav --properties='application.name=spiketone'
use std::{cell::RefCell, io::Cursor, rc::Rc, time::{Duration, Instant}};

use pipewire as pw;
use pw::{node::Node, spa, types::ObjectType};
use spa::{
    param::ParamType,
    pod::{Object, Pod, Property, PropertyFlags, Value, ValueArray, deserialize::PodDeserializer, serialize::PodSerializer},
    utils::SpaTypes,
};

fn props_pod(mute: Option<bool>, vol: Option<f32>) -> Vec<u8> {
    let mut properties = Vec::new();
    if let Some(m) = mute {
        properties.push(Property { key: spa::sys::SPA_PROP_mute, flags: PropertyFlags::empty(), value: Value::Bool(m) });
    }
    if let Some(v) = vol {
        properties.push(Property {
            key: spa::sys::SPA_PROP_channelVolumes,
            flags: PropertyFlags::empty(),
            value: Value::ValueArray(ValueArray::Float(vec![v, v])),
        });
    }
    let obj = Value::Object(Object { type_: SpaTypes::ObjectParamProps.as_raw(), id: ParamType::Props.as_raw(), properties });
    PodSerializer::serialize(Cursor::new(Vec::new()), &obj).unwrap().0.into_inner()
}

fn main() -> Result<(), pw::Error> {
    pw::init();
    let t0 = Instant::now();
    let main_loop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main_loop, None)?;
    let core = context.connect_rc(None)?;
    let registry = core.get_registry_rc()?;

    let node: Rc<RefCell<Option<Node>>> = Rc::new(RefCell::new(None));
    let listener: Rc<RefCell<Option<pw::node::NodeListener>>> = Rc::new(RefCell::new(None));
    let (node_c, listener_c, reg_c) = (node.clone(), listener.clone(), registry.clone());

    let _reg_l = registry
        .add_listener_local()
        .global(move |g| {
            if g.type_ != ObjectType::Node { return; }
            let Some(p) = g.props else { return };
            if p.get("media.class") != Some("Stream/Output/Audio") || p.get("application.name") != Some("spiketone") { return; }
            println!("[{:>5} ms] found node {} ({:?})", t0.elapsed().as_millis(), g.id, p.get("application.name"));
            let n: Node = reg_c.bind(g).expect("bind");
            n.subscribe_params(&[ParamType::Props]);
            let l = n
                .add_listener_local()
                .param(move |_seq, _ty, _idx, _next, pod| {
                    let Some(pod) = pod else { return };
                    if let Ok((_, Value::Object(o))) = PodDeserializer::deserialize_any_from(pod.as_bytes()) {
                        let mut mute = None; let mut cv = None;
                        for p in o.properties {
                            if p.key == spa::sys::SPA_PROP_mute { mute = Some(p.value.clone()); }
                            if p.key == spa::sys::SPA_PROP_channelVolumes { cv = Some(p.value.clone()); }
                        }
                        println!("[{:>5} ms] Props event: mute={mute:?} channelVolumes={cv:?}", t0.elapsed().as_millis());
                    }
                })
                .register();
            *node_c.borrow_mut() = Some(n);
            *listener_c.borrow_mut() = Some(l);
        })
        .register();

    // Script: at 1s mute + 0.042872 (35% on the Pulse scale), at 2s unmute + 1.0, at 3s quit.
    let steps = Rc::new(RefCell::new(0u32));
    let (node_t, steps_t, ml) = (node.clone(), steps.clone(), main_loop.clone());
    let timer = main_loop.loop_().add_timer(move |_| {
        let mut s = steps_t.borrow_mut(); *s += 1;
        let Some(n) = node_t.borrow().as_ref().map(|n| n as *const Node) else { println!("no node found"); ml.quit(); return };
        // SAFETY-free alternative would clone; Node is not Clone, so re-borrow instead.
        let _ = n;
        let guard = node_t.borrow(); let n = guard.as_ref().unwrap();
        match *s {
            1 => { println!("[{:>5} ms] WRITE mute=true vol=0.042872", t0.elapsed().as_millis()); let b = props_pod(Some(true), Some(0.042872)); n.set_param(ParamType::Props, 0, Pod::from_bytes(&b).unwrap()); }
            2 => { println!("[{:>5} ms] WRITE mute=false vol=1.0", t0.elapsed().as_millis()); let b = props_pod(Some(false), Some(1.0)); n.set_param(ParamType::Props, 0, Pod::from_bytes(&b).unwrap()); }
            _ => ml.quit(),
        }
    });
    timer.update_timer(Some(Duration::from_secs(1)), Some(Duration::from_secs(1)));
    main_loop.run();
    Ok(())
}
