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

//! Faces of one event into groups: Seed faces by average linkage at the
//! face threshold under cannot-links (two faces of one photo, the user's
//! corrections), Attach faces to the group they match clearly.

use std::collections::HashSet;

use rayon::prelude::*;

use super::hac::{Dissimilarity, average_linkage};
use super::{FaceInput, GroupingParams, dot};

/// What the user and the last grouping said of an event's faces, indexed like
/// its faces; empty vectors say nothing.
#[derive(Clone, Debug, Default)]
pub struct FaceLinks {
    /// The person the user confirmed a face as.
    pub pinned: Vec<Option<u32>>,
    /// The person a face belonged to before this grouping.
    pub previous: Vec<Option<u32>>,
    /// (face, person) the user said the face is not; sorted.
    pub rejected: Vec<(usize, u32)>,
    /// Pairs of people the user keeps apart, lower id first; sorted.
    pub apart: Vec<(u32, u32)>,
}

impl FaceLinks {
    pub fn pinned(&self, face: usize) -> Option<u32> {
        self.pinned.get(face).copied().flatten()
    }

    pub fn previous(&self, face: usize) -> Option<u32> {
        self.previous.get(face).copied().flatten()
    }

    /// The person the face stands for: the user's, else the last grouping's.
    fn person(&self, face: usize) -> Option<u32> {
        self.pinned(face).or_else(|| self.previous(face))
    }

    pub fn rejects(&self, face: usize, person: u32) -> bool {
        self.rejected.binary_search(&(face, person)).is_ok()
    }

    pub fn kept_apart(&self, a: u32, b: u32) -> bool {
        a != b && self.apart.binary_search(&(a.min(b), a.max(b))).is_ok()
    }

    /// The two faces never share a group: confirmed as two people, standing
    /// for two people kept apart, or one rejected from the other's person.
    pub fn cannot_link(&self, a: usize, b: usize) -> bool {
        if let (Some(pa), Some(pb)) = (self.pinned(a), self.pinned(b))
            && pa != pb
        {
            return true;
        }
        let (pa, pb) = (self.person(a), self.person(b));
        if let (Some(pa), Some(pb)) = (pa, pb)
            && self.kept_apart(pa, pb)
        {
            return true;
        }
        pb.is_some_and(|person| self.rejects(a, person))
            || pa.is_some_and(|person| self.rejects(b, person))
    }
}

/// The faces of one event and their unit vectors.
pub struct EventFaces<'a> {
    pub faces: &'a [FaceInput],
    /// `dim` values per face, in the order of `faces`.
    pub vectors: &'a [f32],
    pub dim: usize,
    pub links: &'a FaceLinks,
}

impl EventFaces<'_> {
    pub fn vector(&self, face: usize) -> &[f32] {
        &self.vectors[face * self.dim..(face + 1) * self.dim]
    }

    pub fn similarity(&self, a: usize, b: usize) -> f32 {
        dot(self.vector(a), self.vector(b))
    }

    fn apart(&self, a: usize, b: usize) -> bool {
        self.faces[a].photo == self.faces[b].photo || self.links.cannot_link(a, b)
    }
}

/// Each face's group, numbered from 0; `None` for a face left out. Seeds
/// confirmed as one person start in one cluster. An Attach face joins the
/// group whose mean similarity over its three closest Seeds reaches
/// `threshold` and beats the next group by the attach margin, a group that
/// holds a face it cannot share a group with not counting; of two faces of
/// one photo that would join one group, the closer joins.
pub fn group_event(
    event: &EventFaces<'_>,
    params: &GroupingParams,
    threshold: f32,
) -> Vec<Option<usize>> {
    let n = event.faces.len();
    let seeds: Vec<usize> = (0..n)
        .filter(|&face| params.is_seed(&event.faces[face]))
        .collect();
    let mut group = vec![None; n];
    if seeds.is_empty() {
        return group;
    }
    let matrix = Dissimilarity::new(seeds.len(), |a, b| {
        let (a, b) = (seeds[a], seeds[b]);
        if event.apart(a, b) {
            f32::INFINITY
        } else {
            1.0 - event.similarity(a, b)
        }
    });
    let labels = average_linkage(
        matrix,
        &confirmed_together(event.links, &seeds),
        f64::from(1.0 - threshold),
    );
    let groups = labels.iter().max().map_or(0, |last| last + 1);
    let mut members = vec![Vec::new(); groups];
    for (&face, &label) in seeds.iter().zip(&labels) {
        group[face] = Some(label);
        members[label].push(face);
    }
    let mut joined: Vec<(usize, usize, f32)> = (0..n)
        .into_par_iter()
        .filter(|&face| params.is_attach(&event.faces[face]))
        .filter_map(|face| {
            attach_to(event, face, &members, threshold, params.attach_margin)
                .map(|(label, score)| (face, label, score))
        })
        .collect();
    joined.sort_by(|a, b| b.2.total_cmp(&a.2));
    let mut taken: HashSet<(u32, usize)> = HashSet::new();
    for (face, label, _) in joined {
        if taken.insert((event.faces[face].photo, label)) {
            group[face] = Some(label);
        }
    }
    group
}

/// The Seeds (by their place in `seeds`) the user confirmed as one person.
fn confirmed_together(links: &FaceLinks, seeds: &[usize]) -> Vec<Vec<usize>> {
    let mut sets: Vec<(u32, Vec<usize>)> = Vec::new();
    for (place, &face) in seeds.iter().enumerate() {
        let Some(person) = links.pinned(face) else {
            continue;
        };
        match sets.iter_mut().find(|(known, _)| *known == person) {
            Some((_, set)) => set.push(place),
            None => sets.push((person, vec![place])),
        }
    }
    sets.into_iter().map(|(_, set)| set).collect()
}

/// The group an Attach face joins and its score there.
fn attach_to(
    event: &EventFaces<'_>,
    face: usize,
    members: &[Vec<usize>],
    threshold: f32,
    margin: f32,
) -> Option<(usize, f32)> {
    let mut best: Option<(usize, f32)> = None;
    let mut second = f32::NEG_INFINITY;
    for (label, seeds) in members.iter().enumerate() {
        if seeds.iter().any(|&seed| event.apart(face, seed)) {
            continue;
        }
        let mut similarities: Vec<f32> = seeds
            .iter()
            .map(|&seed| event.similarity(face, seed))
            .collect();
        similarities.sort_by(|a, b| b.total_cmp(a));
        let top = &similarities[..similarities.len().min(3)];
        let score = top.iter().sum::<f32>() / top.len() as f32;
        match best {
            Some((_, first)) if score <= first => second = second.max(score),
            _ => {
                if let Some((_, first)) = best {
                    second = second.max(first);
                }
                best = Some((label, score));
            }
        }
    }
    best.filter(|&(_, score)| score >= threshold && score - second >= margin)
}
