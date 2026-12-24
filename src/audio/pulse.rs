// PipeWire's PulseAudio compatibility server exposes desktop outputs, including Bluetooth.
// Open the ALSA pulse plugin explicitly so the server can identify our stream by PID.
use super::{DeviceSinkBuilder, DeviceTrait, HostTrait, MixerDeviceSink, OutputDevice, cpal};
use serde_json::Value;
use std::process::Command;

fn pactl(args: &[&str]) -> Option<Vec<u8>> {
    let result = Command::new("pactl").args(args).output().ok()?;
    result.status.success().then_some(result.stdout)
}

fn list(kind: &str) -> Option<Vec<Value>> {
    serde_json::from_slice(&pactl(&["-f", "json", "list", kind])?).ok()
}

fn plugin() -> Option<cpal::Device> {
    cpal::default_host()
        .devices()
        .ok()?
        .find(|d| d.id().is_ok_and(|id| id.1 == "pulse"))
}

pub(super) fn devices() -> Option<Vec<OutputDevice>> {
    plugin()?;
    let sinks = list("sinks")?;
    let default = pactl(&["get-default-sink"]).unwrap_or_default();
    Some(outputs(&sinks, String::from_utf8_lossy(&default).trim()))
}

fn outputs(sinks: &[Value], default: &str) -> Vec<OutputDevice> {
    let mut devices: Vec<_> = sinks
        .iter()
        .filter_map(|sink| {
            let name = sink["name"].as_str()?;
            let props = &sink["properties"];
            if matches!(name, "" | "auto_null")
                || (props["factory.name"] == "support.null-audio-sink"
                    && props["media.class"] == "Audio/Duplex")
            {
                return None;
            }
            let label = sink["description"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(name);
            Some(OutputDevice {
                id: format!("pulse:{name}"),
                label: label.to_owned(),
                system_default: name == default,
            })
        })
        .collect();
    devices.sort_by_key(|d| !d.system_default);
    devices
}

fn stream_id(inputs: &[Value], pid: &str) -> Option<u64> {
    let mut own = inputs
        .iter()
        .filter(|input| input["properties"]["application.process.id"] == pid);
    let id = own.next()?["index"].as_u64()?;
    own.next().is_none().then_some(id)
}

pub(super) fn open(target: &str) -> Result<MixerDeviceSink, ()> {
    let mut output = DeviceSinkBuilder::from_device(plugin().ok_or(())?)
        .map_err(|_| ())?
        .open_sink_or_fallback()
        .map_err(|_| ())?;
    output.log_on_drop(false);
    let inputs = list("sink-inputs").ok_or(())?;
    let stream = stream_id(&inputs, &std::process::id().to_string()).ok_or(())?;
    pactl(&["move-sink-input", &stream.to_string(), target]).ok_or(())?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn desktop_outputs_keep_routing_ids_and_skip_dummy_sinks() {
        let devices = outputs(
            &[
                json!({"name":"auto_null"}),
                json!({"name":"virtual-mic","properties":{"factory.name":"support.null-audio-sink","media.class":"Audio/Duplex"}}),
                json!({"name":"speaker","description":"Speaker","state":"SUSPENDED"}),
                json!({"name":"bluez_output.1","description":"Buds"}),
            ],
            "bluez_output.1",
        );
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].label, "Buds");
        assert_eq!(devices[0].id, "pulse:bluez_output.1");
        assert!(devices[0].system_default);
        assert!(!devices[1].system_default);
    }

    #[test]
    fn only_route_an_unambiguous_stream_owned_by_this_process() {
        let own = json!({"index":4,"properties":{"application.process.id":"42"}});
        let other = json!({"index":5,"properties":{"application.process.id":"43"}});
        assert_eq!(stream_id(&[other, own.clone()], "42"), Some(4));
        assert_eq!(stream_id(&[own.clone(), own], "42"), None);
        assert_eq!(stream_id(&[json!({"index":3})], "42"), None);
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires a running desktop audio server and a target sink"]
fn silent_output_route() {
    let target = std::env::var("FKMUSIC_TEST_SINK").unwrap();
    let outputs = devices().unwrap();
    assert!(outputs.iter().any(|d| d.id == format!("pulse:{target}")));
    let _output = open(&target).expect("open pulse output");
    let sinks = list("sinks").unwrap();
    let sink = sinks.iter().find(|s| s["name"] == target).unwrap();
    let inputs = list("sink-inputs").unwrap();
    let stream = stream_id(&inputs, &std::process::id().to_string()).unwrap();
    let input = inputs.iter().find(|s| s["index"] == stream).unwrap();
    assert_eq!(input["sink"], sink["index"]);
}
