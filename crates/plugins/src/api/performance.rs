use std::collections::VecDeque;
use std::time::{Duration,Instant};
use crate::vm::{Data, Execution, Result, Value};

#[derive(Default)]
pub(super) struct TickRates {
    start: Option<Instant>,
    ticks: u32,
    samples: VecDeque<Duration>,
}

impl TickRates {
    pub fn tick(&mut self,now: Instant) {
        let Some(start)=self.start else {self.start=Some(now);return};
        self.ticks+=1;
        if self.ticks==20 {
            if self.samples.len()==900 {self.samples.pop_front();}
            self.samples.push_back(now.duration_since(start));
            self.start=Some(now);
            self.ticks=0;
        }
    }

    pub(super) fn read(&self, seconds: usize)->f64 {
        let count=self.samples.len().min(seconds);
        let elapsed=self.samples.iter().rev().take(count).sum::<Duration>().as_secs_f64();
        let duration=elapsed+(seconds-count) as f64;
        if duration==0.0 {20.0}else{20.0*seconds as f64/duration}
    }
}

impl Execution<'_> {
    pub(crate) fn tps(&mut self)->Result<Value>{
        let samples=[60,300,900].into_iter()
            .map(|window|Value::Double(self.vm.bindings.rates.read(window))).collect();
        self.allocate("[D",Data::Values(samples))
    }

    pub(super) fn tick_times(&mut self)->Result<Value>{
        let samples=self.server()?.tick_times().iter().map(|&time|Value::Long(time as i64)).collect();
        self.allocate("[J",Data::Values(samples))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn averages_elapsed_time_over_the_requested_sample_window(){
        let mut rates=TickRates::default();
        let mut now=Instant::now();
        rates.tick(now);
        assert_eq!(rates.read(60),20.0);
        for _ in 0..1200 {now+=Duration::from_millis(100);rates.tick(now);}
        assert_eq!(rates.read(60),10.0);
        assert_eq!(rates.read(300),6000.0/360.0);
        for _ in 0..18000 {now+=Duration::from_millis(50);rates.tick(now);}
        assert_eq!(rates.samples.len(),900);
        assert_eq!(rates.read(900),20.0);
    }
}
