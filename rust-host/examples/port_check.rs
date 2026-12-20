fn main() {
    let ports = ai_monitor::usb::serial::ports().unwrap();
    for p in ports {
        println!("{} candidate={}", p.name, p.supported)
    }
}
