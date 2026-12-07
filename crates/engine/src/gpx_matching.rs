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

//! Gap-specific indexes reference immutable parsed points; overlap lookup stays logarithmic.
use super::{GpsLocation, MatchKind, Point, Track};
use chrono::{DateTime, Utc};
use std::sync::Arc;

struct Run {
    segment: usize,
    start: usize,
    end: usize,
}

pub struct TrackMatcher {
    track: Arc<Track>,
    runs: Vec<Run>,
    prefix_end: Vec<DateTime<Utc>>,
    endpoints: Vec<(usize, usize)>,
}

impl TrackMatcher {
    pub fn new(track: Arc<Track>, max_gap_seconds: i64) -> Self {
        let mut runs = Vec::new();
        for (segment, points) in track.segments.iter().enumerate() {
            let mut start = 0;
            for index in 1..points.len() {
                let duration = (points[index].time - points[index - 1].time).as_seconds_f64();
                if duration <= 0.0 || duration > max_gap_seconds as f64 {
                    runs.push(Run {
                        segment,
                        start,
                        end: index,
                    });
                    start = index;
                }
            }
            runs.push(Run {
                segment,
                start,
                end: points.len(),
            });
        }
        runs.sort_by_key(|run| track.segments[run.segment][run.start].time);
        let mut prefix_end = Vec::with_capacity(runs.len());
        let mut endpoints = Vec::new();
        for run in &runs {
            let end = track.segments[run.segment][run.end - 1].time;
            prefix_end.push(
                prefix_end
                    .last()
                    .copied()
                    .map_or(end, |prior: DateTime<Utc>| prior.max(end)),
            );
            endpoints.push((run.segment, run.start));
            if run.end - run.start > 1 {
                endpoints.push((run.segment, run.end - 1));
            }
        }
        endpoints.sort_by_key(|(segment, index)| track.segments[*segment][*index].time);
        Self {
            track,
            runs,
            prefix_end,
            endpoints,
        }
    }

    pub fn allocated_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.track.allocated_bytes()
            + self.runs.capacity() * std::mem::size_of::<Run>()
            + self.prefix_end.capacity() * std::mem::size_of::<DateTime<Utc>>()
            + self.endpoints.capacity() * std::mem::size_of::<(usize, usize)>()
    }

    fn points(&self, run: &Run) -> &[Point] {
        &self.track.segments[run.segment][run.start..run.end]
    }

    fn endpoint(&self, (segment, index): (usize, usize)) -> &Point {
        &self.track.segments[segment][index]
    }

    pub fn match_time(
        &self,
        time: DateTime<Utc>,
        tolerance_seconds: i64,
    ) -> (MatchKind, Option<GpsLocation>) {
        let Some(tolerance) = chrono::Duration::try_seconds(tolerance_seconds)
            .filter(|value| *value >= chrono::Duration::zero())
        else {
            return (MatchKind::OutsideTrack, None);
        };
        let eligible = self
            .runs
            .partition_point(|run| self.points(run)[0].time <= time);
        let covering = self.prefix_end[..eligible].partition_point(|end| *end < time);
        if covering < eligible {
            let points = self.points(&self.runs[covering]);
            let index = points.partition_point(|point| point.time < time);
            if let Some(point) = points.get(index)
                && point.time == time
            {
                return (MatchKind::Nearest, Some(point.location));
            }
            if index > 0 && index < points.len() {
                let a = &points[index - 1];
                let b = &points[index];
                let duration = b.time.signed_duration_since(a.time).as_seconds_f64();
                if duration <= 0.0 || !duration.is_finite() {
                    return (MatchKind::OutsideTrack, None);
                }
                let t = time.signed_duration_since(a.time).as_seconds_f64() / duration;
                let longitude_delta =
                    (b.location.longitude - a.location.longitude + 540.0).rem_euclid(360.0) - 180.0;
                return (
                    MatchKind::Interpolated,
                    Some(GpsLocation {
                        latitude: a.location.latitude
                            + t * (b.location.latitude - a.location.latitude),
                        longitude: (a.location.longitude + t * longitude_delta + 540.0)
                            .rem_euclid(360.0)
                            - 180.0,
                        altitude_meters: a
                            .location
                            .altitude_meters
                            .zip(b.location.altitude_meters)
                            .map(|(a, b)| (1.0 - t) * a + t * b),
                    }),
                );
            }
        }
        // Outside every segment only endpoints can be nearest in time.
        let index = self
            .endpoints
            .partition_point(|point| self.endpoint(*point).time < time);
        let nearest = [
            index.checked_sub(1).and_then(|i| self.endpoints.get(i)),
            self.endpoints.get(index),
        ]
        .into_iter()
        .flatten()
        .map(|point| self.endpoint(*point))
        .min_by_key(|point| (point.time - time).abs());
        match nearest {
            Some(point) if (point.time - time).abs() <= tolerance => {
                (MatchKind::Nearest, Some(point.location))
            }
            _ => (MatchKind::OutsideTrack, None),
        }
    }
}
