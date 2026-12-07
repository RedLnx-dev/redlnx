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

//! Groups into people: a regrouped group keeps the person the user or the
//! last grouping gave its faces, else joins an existing person through its
//! best faces, else forms new people with the other groups by average linkage.

use rayon::prelude::*;

use super::event::{EventFaces, FaceLinks};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::hac::{Dissimilarity, average_linkage_watched};
use super::{GroupingParams, dot};

/// Faces that stand for a group: at most this many.
const PROTOTYPES: usize = 5;

/// Pairs of prototypes whose mean is a group similarity.
const BEST_PAIRS: usize = 3;

/// What a pair short of [`BEST_PAIRS`] counts: a group of one or two
/// prototypes facing one of one never reaches a person threshold.
const MISSING_PAIR: f32 = -9.0;

/// A person of the catalog or one this grouping creates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonRef {
    Known(u32),
    New(usize),
}

/// A known person's best faces in one event that is not regrouped.
pub struct KnownPrototypes {
    pub person: u32,
    /// Unit vectors, `dim` values each.
    pub prototypes: Vec<f32>,
}

pub struct EventGroup {
    /// Faces of the event.
    pub members: Vec<usize>,
    /// Their photos, sorted, once each.
    pub photos: Vec<u32>,
    /// Its Seed faces of the highest norm, else its faces of the highest
    /// norm, at most five, `dim` values each.
    pub prototypes: Vec<f32>,
    /// The person the user confirmed one of its faces as, else the one more
    /// than half of its previously grouped faces belonged to.
    pub inherited: Option<u32>,
    /// People one of its faces was rejected from or is kept apart from.
    pub vetoed: Vec<u32>,
    pub person: Option<PersonRef>,
}

/// An event's groups once grouped.
pub struct GroupedEvent {
    /// Each face's group.
    pub group_of: Vec<Option<usize>>,
    pub groups: Vec<EventGroup>,
}

impl GroupedEvent {
    pub fn new(
        event: &EventFaces<'_>,
        params: &GroupingParams,
        group_of: Vec<Option<usize>>,
    ) -> Self {
        let count = group_of.iter().flatten().max().map_or(0, |last| last + 1);
        let mut members = vec![Vec::new(); count];
        for (face, group) in group_of.iter().enumerate() {
            if let Some(group) = group {
                members[*group].push(face);
            }
        }
        let groups = members
            .into_iter()
            .map(|members| {
                let mut photos: Vec<u32> = members
                    .iter()
                    .map(|&face| event.faces[face].photo)
                    .collect();
                photos.sort_unstable();
                photos.dedup();
                EventGroup {
                    prototypes: prototypes(event, params, &members),
                    inherited: inherited(event.links, &members),
                    vetoed: vetoed(event.links, &members),
                    photos,
                    members,
                    person: None,
                }
            })
            .collect();
        Self { group_of, groups }
    }

    /// Each face's person: its group's, unless the user rejected the face from
    /// that person.
    pub fn face_people(&self, links: &FaceLinks) -> Vec<Option<PersonRef>> {
        self.group_of
            .iter()
            .enumerate()
            .map(|(face, group)| {
                let person = self.groups[(*group)?].person?;
                match person {
                    PersonRef::Known(known) if links.rejects(face, known) => None,
                    _ => Some(person),
                }
            })
            .collect()
    }
}

fn prototypes(event: &EventFaces<'_>, params: &GroupingParams, members: &[usize]) -> Vec<f32> {
    let seeds: Vec<usize> = members
        .iter()
        .copied()
        .filter(|&face| params.is_seed(&event.faces[face]))
        .collect();
    let mut chosen = if seeds.is_empty() {
        members.to_vec()
    } else {
        seeds
    };
    chosen.sort_by(|&a, &b| event.faces[b].norm.total_cmp(&event.faces[a].norm));
    chosen.truncate(PROTOTYPES);
    chosen
        .iter()
        .flat_map(|&face| event.vector(face).iter().copied())
        .collect()
}

fn inherited(links: &FaceLinks, members: &[usize]) -> Option<u32> {
    let pinned = majority(members.iter().filter_map(|&face| links.pinned(face)), 0);
    pinned.or_else(|| {
        let previous: Vec<u32> = members
            .iter()
            .filter_map(|&face| links.previous(face))
            .collect();
        let half = previous.len() / 2;
        majority(previous.into_iter(), half)
    })
}

/// The most frequent person if it occurs more than `floor` times.
fn majority(people: impl Iterator<Item = u32>, floor: usize) -> Option<u32> {
    let mut counts: Vec<(u32, usize)> = Vec::new();
    for person in people {
        match counts.iter_mut().find(|(known, _)| *known == person) {
            Some((_, count)) => *count += 1,
            None => counts.push((person, 1)),
        }
    }
    counts
        .into_iter()
        .max_by_key(|&(person, count)| (count, std::cmp::Reverse(person)))
        .filter(|&(_, count)| count > floor)
        .map(|(person, _)| person)
}

fn vetoed(links: &FaceLinks, members: &[usize]) -> Vec<u32> {
    let mut vetoed: Vec<u32> = links
        .rejected
        .iter()
        .filter(|(face, _)| members.contains(face))
        .map(|&(_, person)| person)
        .collect();
    for &face in members {
        if let Some(person) = links.pinned(face).or_else(|| links.previous(face)) {
            vetoed.extend(links.apart.iter().filter_map(|&(a, b)| {
                (a == person)
                    .then_some(b)
                    .or_else(|| (b == person).then_some(a))
            }));
        }
    }
    vetoed.sort_unstable();
    vetoed.dedup();
    vetoed
}

/// Mean of the three closest pairs of two sets of prototypes.
pub fn group_similarity(a: &[f32], b: &[f32], dim: usize) -> f32 {
    let mut best = [f32::NEG_INFINITY; BEST_PAIRS];
    let mut pairs = 0;
    for x in a.chunks_exact(dim) {
        for y in b.chunks_exact(dim) {
            let similarity = dot(x, y);
            pairs += 1;
            if similarity > best[BEST_PAIRS - 1] {
                best[BEST_PAIRS - 1] = similarity;
                best.sort_by(|p, q| q.total_cmp(p));
            }
        }
    }
    for missing in best.iter_mut().skip(pairs) {
        *missing = MISSING_PAIR;
    }
    best.iter().sum::<f32>() / BEST_PAIRS as f32
}

/// A group as the people step reads it.
pub struct GroupView<'a> {
    pub event: usize,
    pub prototypes: &'a [f32],
    pub photos: &'a [u32],
}

/// People from groups: average linkage of their similarities at
/// `threshold`, two groups of one event that share a photo never joining.
/// Then, in order, a group with a partner in another event whose best match
/// in another event beats the second by less than `margin`, the two
/// belonging to different people, becomes a person of its own. Returns each
/// group's person, numbered from 0. `advance` hears the work done, of two
/// units a group: its row of similarities, then its place in the linkage.
pub fn people_of_groups(
    groups: &[GroupView<'_>],
    dim: usize,
    threshold: f32,
    margin: f32,
    advance: &(dyn Fn(usize) + Sync),
) -> Vec<usize> {
    let k = groups.len();
    let rows = AtomicUsize::new(0);
    let similarity =
        |a: usize, b: usize| group_similarity(groups[a].prototypes, groups[b].prototypes, dim);
    let matrix = Dissimilarity::new(k, |a, b| {
        if b == a + 1 {
            let done = rows.fetch_add(1, Ordering::Relaxed) + 1;
            if done.is_multiple_of(ADVANCE_EVERY) {
                advance(done);
            }
        }
        let (ga, gb) = (&groups[a], &groups[b]);
        if ga.event == gb.event && shares(ga.photos, gb.photos) {
            f32::INFINITY
        } else {
            1.0 - similarity(a, b)
        }
    });
    // The two best matches in other events, read before the merges rewrite
    // the matrix.
    let foreign: Vec<[Option<(usize, f32)>; 2]> = (0..k)
        .into_par_iter()
        .map(|a| {
            let mut best: [Option<(usize, f32)>; 2] = [None, None];
            for b in (0..k).filter(|&b| groups[b].event != groups[a].event) {
                let value = 1.0 - matrix.distance(a, b);
                if best[0].is_none_or(|(_, first)| value > first) {
                    best = [Some((b, value)), best[0]];
                } else if best[1].is_none_or(|(_, second)| value > second) {
                    best[1] = Some((b, value));
                }
            }
            best
        })
        .collect();
    advance(k);
    let mut person =
        average_linkage_watched(matrix, &[], f64::from(1.0 - threshold), &mut |settled| {
            advance(k + settled)
        });
    advance(2 * k);
    let mut next = person.iter().max().map_or(0, |last| last + 1);
    for a in 0..k {
        let partnered =
            (0..k).any(|b| person[b] == person[a] && groups[b].event != groups[a].event);
        if let ([Some((first, s1)), Some((second, s2))], true) = (foreign[a], partnered)
            && s1 - s2 < margin
            && person[second] != person[first]
        {
            person[a] = next;
            next += 1;
        }
    }
    person
}

fn shares(a: &[u32], b: &[u32]) -> bool {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => return true,
        }
    }
    false
}

/// Give every group of the regrouped `events` its person: the inherited one
/// first (larger groups first, never two groups of one event that share a
/// photo), then for a group of two faces or more the known person whose best
/// faces in another event match it at the person threshold ahead of the next
/// person by the person margin, then new people among the rest. Returns how
/// many new people there are. `advance` hears the work done and the whole of
/// it, three units for each group that waits for a person.
pub fn assign_people(
    events: &mut [GroupedEvent],
    known: &[KnownPrototypes],
    dim: usize,
    params: &GroupingParams,
    advance: &(dyn Fn(usize, usize) + Sync),
) -> usize {
    for event in events.iter_mut() {
        let mut order: Vec<usize> = (0..event.groups.len()).collect();
        order.sort_by_key(|&group| std::cmp::Reverse(event.groups[group].members.len()));
        for group in order {
            let Some(person) = event.groups[group].inherited else {
                continue;
            };
            if !event.groups[group].vetoed.contains(&person)
                && !clashes(event, group, PersonRef::Known(person))
            {
                event.groups[group].person = Some(PersonRef::Known(person));
            }
        }
    }
    let waiting = unplaced(events);
    let whole = waiting.len() * 3;
    let links = link_to_known(events, &waiting, known, dim, params, &|done| {
        advance(done, whole)
    });
    for (event, group, person) in links {
        events[event].groups[group].person = Some(PersonRef::Known(person));
    }
    let rest = unplaced(events);
    // A group that found its person has no more work to wait for.
    let placed = waiting.len() + 2 * (waiting.len() - rest.len());
    let views: Vec<GroupView<'_>> = rest
        .iter()
        .map(|&(e, g)| GroupView {
            event: e,
            prototypes: &events[e].groups[g].prototypes,
            photos: &events[e].groups[g].photos,
        })
        .collect();
    let people = people_of_groups(
        &views,
        dim,
        params.person_threshold,
        params.person_margin,
        &|done| advance(placed + done, whole),
    );
    let mut numbers: Vec<usize> = Vec::new();
    for (&(e, g), person) in rest.iter().zip(people) {
        let number = match numbers.iter().position(|&known| known == person) {
            Some(number) => number,
            None => {
                numbers.push(person);
                numbers.len() - 1
            }
        };
        events[e].groups[g].person = Some(PersonRef::New(number));
    }
    numbers.len()
}

/// Another group of the event already holds `person` and shares a photo.
fn clashes(event: &GroupedEvent, group: usize, person: PersonRef) -> bool {
    event.groups.iter().enumerate().any(|(other, candidate)| {
        other != group
            && candidate.person == Some(person)
            && shares(&candidate.photos, &event.groups[group].photos)
    })
}

/// Groups told between two calls of a step's `advance`.
const ADVANCE_EVERY: usize = 64;

/// The (event, group) of every group of two faces or more without a person.
fn unplaced(events: &[GroupedEvent]) -> Vec<(usize, usize)> {
    events
        .iter()
        .enumerate()
        .flat_map(|(e, event)| {
            event
                .groups
                .iter()
                .enumerate()
                .filter(|(_, group)| group.person.is_none() && group.members.len() >= 2)
                .map(move |(g, _)| (e, g))
        })
        .collect()
}

/// (event, group, person) for each of the `pending` groups that joins a
/// known person; `advance` hears how many were looked at.
fn link_to_known(
    events: &[GroupedEvent],
    pending: &[(usize, usize)],
    known: &[KnownPrototypes],
    dim: usize,
    params: &GroupingParams,
    advance: &(dyn Fn(usize) + Sync),
) -> Vec<(usize, usize, u32)> {
    let looked = AtomicUsize::new(0);
    // Known people's faces: outside the regrouped events, and the groups that
    // inherited a person.
    let mut sets: Vec<(u32, Option<usize>, &[f32])> = known
        .iter()
        .map(|set| (set.person, None, set.prototypes.as_slice()))
        .collect();
    for (e, event) in events.iter().enumerate() {
        for group in &event.groups {
            if let Some(PersonRef::Known(person)) = group.person {
                sets.push((person, Some(e), &group.prototypes));
            }
        }
    }
    pending
        .par_iter()
        .filter_map(|&(e, g)| {
            let done = looked.fetch_add(1, Ordering::Relaxed) + 1;
            if done.is_multiple_of(ADVANCE_EVERY) || done == pending.len() {
                advance(done);
            }
            let group = &events[e].groups[g];
            let mut scores: Vec<(u32, f32)> = Vec::new();
            for &(person, event, prototypes) in &sets {
                if event == Some(e)
                    || group.vetoed.contains(&person)
                    || clashes(&events[e], g, PersonRef::Known(person))
                {
                    continue;
                }
                let similarity = group_similarity(&group.prototypes, prototypes, dim);
                match scores.iter_mut().find(|(known, _)| *known == person) {
                    Some((_, best)) => *best = best.max(similarity),
                    None => scores.push((person, similarity)),
                }
            }
            scores.sort_by(|a, b| b.1.total_cmp(&a.1));
            let (person, first) = *scores.first()?;
            let second = scores
                .get(1)
                .map_or(f32::NEG_INFINITY, |&(_, second)| second);
            (first >= params.person_threshold && first - second >= params.person_margin)
                .then_some((e, g, person))
        })
        .collect()
}
