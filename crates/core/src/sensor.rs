//! Sensors and Pause: while Paused, every Sensor is stopped at its source,
//! not just ignored (GLOSSARY: Sensor, Pause).

pub trait Sensor {
    fn name(&self) -> &'static str;
    fn start(&mut self);
    fn stop(&mut self);
    fn running(&self) -> bool;
}

pub struct Sensors {
    sensors: Vec<Box<dyn Sensor>>,
    paused: bool,
}

impl Sensors {
    /// Starts every Sensor.
    pub fn start(mut sensors: Vec<Box<dyn Sensor>>) -> Self {
        sensors.iter_mut().for_each(|sensor| sensor.start());
        Self { sensors, paused: false }
    }

    pub fn pause(&mut self) {
        self.sensors.iter_mut().for_each(|sensor| sensor.stop());
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.sensors.iter_mut().for_each(|sensor| sensor.start());
        self.paused = false;
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// The Sensors currently capturing.
    pub fn running(&self) -> Vec<&'static str> {
        self.sensors.iter().filter(|sensor| sensor.running()).map(|sensor| sensor.name()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(&'static str, bool);

    impl Sensor for Fake {
        fn name(&self) -> &'static str {
            self.0
        }
        fn start(&mut self) {
            self.1 = true;
        }
        fn stop(&mut self) {
            self.1 = false;
        }
        fn running(&self) -> bool {
            self.1
        }
    }

    #[test]
    fn pause_stops_every_sensor_and_resume_starts_them_again() {
        let mut sensors = Sensors::start(vec![Box::new(Fake("focus", false)), Box::new(Fake("browser", false))]);
        assert_eq!(sensors.running(), ["focus", "browser"]);
        sensors.pause();
        assert!(sensors.paused() && sensors.running().is_empty());
        sensors.resume();
        assert_eq!(sensors.running(), ["focus", "browser"]);
    }
}
