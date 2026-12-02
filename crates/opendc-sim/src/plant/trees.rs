//! How cables between the same equipment and rings of switches behave:
//! spanning tree and the loops it stops, aggregation groups, and what has no
//! backup.

use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use opendc_data::defs::{Medium, SpanningTree};
use opendc_data::{Id, Registry};

use super::{End, Network, Plant, PowerFlow};
use crate::campus::Campus;
use crate::{CommandError as E, Complexity};

/// The most cables in one aggregation group.
pub const MAX_GROUP: usize = 8;
/// How long a switch with the classic spanning tree takes over a spare cable,
/// counted from the minute in which it lost the other.
pub const SETTLE_MINUTES: u8 = 2;

/// One way between two pieces of equipment: a cable, or cables that work as
/// one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Edge {
    pub a: u32,
    pub b: u32,
    /// In Mb/s, all of its cables together.
    pub speed: u32,
    /// Its cables, lowest number first. That one stands for them all.
    pub cables: Vec<u32>,
}

impl Edge {
    pub fn primary(&self) -> u32 {
        self.cables[0]
    }

    fn other(&self, gear: u32) -> u32 {
        if self.a == gear { self.b } else { self.a }
    }
}

/// A way between two switches as spanning tree sees it.
struct Way {
    a: u32,
    b: u32,
    speed: u32,
    /// The edges that make it up, by their place in the mesh.
    parts: Vec<usize>,
}

impl Way {
    fn other(&self, node: u32) -> u32 {
        if self.a == node { self.b } else { self.a }
    }
}

/// The cabling between equipment as it carries traffic.
#[derive(Default)]
pub(super) struct Mesh {
    pub edges: Vec<Edge>,
    /// The sets of cables that work as one. Between a device and a pair of
    /// switches, a set covers the ways to both.
    pub bundles: Vec<Vec<u32>>,
    /// The pairs of switches that share such a set.
    pub twins: BTreeSet<(u32, u32)>,
    /// Cables to a router that is not to be used, and that router.
    pub unpaired: Vec<(u32, u32)>,
    /// Switches taken down by a loop.
    pub looped: BTreeSet<u32>,
    /// The ways, by their place in `edges`, that spanning tree holds shut so
    /// that traffic goes by way of the chosen root.
    pub blocked: BTreeSet<usize>,
}

/// Something that equipment cannot get online without.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Single {
    Device(u32),
    Cable(u32),
    /// All the internet lines in reach are of this provider.
    Provider(Id),
}

impl Plant {
    /// The level of the network part of the game.
    pub fn network_level(&self) -> Complexity {
        self.net_level
    }

    /// The spanning tree that a switch runs. None for a router, a server or
    /// anything else.
    pub fn spanning_tree(&self, registry: &Registry, id: u32) -> Option<SpanningTree> {
        let spec = self.switch_spec(registry, id)?;
        if spec.routing.is_some() {
            return None;
        }
        Some(spec.spanning_tree.unwrap_or(SpanningTree::Rapid))
    }

    /// Whether a switch is one that loops can go through.
    fn is_bridge(&self, registry: &Registry, id: u32) -> bool {
        self.spanning_tree(registry, id).is_some()
    }

    /// Whether equipment is excused from what spare cables and loops do.
    pub fn loops_excused(&self, id: u32) -> bool {
        self.item(id).is_some_and(|g| g.exempt || g.before_trees)
    }

    /// Whether a switch does nothing to stop a loop through it.
    fn lets_loops_be(&self, registry: &Registry, id: u32) -> bool {
        let expert = self.net_level == Complexity::Expert;
        let off = expert && self.item(id).is_some_and(|g| g.tree_off);
        !self.loops_excused(id)
            && match self.spanning_tree(registry, id) {
                Some(SpanningTree::None) => true,
                Some(_) => off,
                None => false,
            }
    }

    /// The cables between equipment that carry traffic, as they stand, put
    /// together where they work as one.
    fn net_edges(&self, registry: &Registry, campus: &Campus, power: &PowerFlow) -> Vec<Edge> {
        // Cables that work as one share both ends, a speed and this mark.
        let mut together: BTreeMap<(u32, u32, u32, u32), Vec<u32>> = BTreeMap::new();
        for (id, link) in self.links().filter(|(_, l)| l.works()) {
            let (End::Net { gear: a, .. }, End::Net { gear: b, .. }) = (link.a, link.b) else {
                continue;
            };
            if !(power.running(a) && power.running(b))
                || [link.a, link.b]
                    .iter()
                    .any(|&end| self.management_only(registry, end))
            {
                continue;
            }
            let Some(speed) = self.link_speed(registry, campus, link) else {
                continue;
            };
            let mark = match self.net_level {
                Complexity::Technician => 0,
                Complexity::Engineer => id,
                Complexity::Expert => link.group.unwrap_or(id),
            };
            // A cable from a device to itself works with no other.
            let mark = if a == b { id } else { mark };
            together
                .entry((a.min(b), a.max(b), speed, mark))
                .or_default()
                .push(id);
        }
        let mut edges: Vec<Edge> = together
            .into_iter()
            .map(|((a, b, speed, _), cables)| Edge {
                a,
                b,
                speed: speed.saturating_mul(u32::try_from(cables.len()).unwrap_or(1)),
                cables,
            })
            .collect();
        edges.sort_by_key(Edge::primary);
        edges
    }

    /// Joins the cables of a group that go to both switches of a pair: each
    /// way then runs at the speed of them all. Gives the sets of cables that
    /// work as one.
    fn join_over_pairs(&self, edges: &mut [Edge], nodes: &BTreeMap<u32, u32>, mesh: &mut Mesh) {
        let node = |g: u32| nodes.get(&g).copied().unwrap_or(g);
        let mut sets: BTreeMap<(u32, u32, u32, bool), Vec<usize>> = BTreeMap::new();
        for (i, edge) in edges.iter().enumerate() {
            let (a, b) = (node(edge.a), node(edge.b));
            let group = self.link(edge.primary()).and_then(|l| l.group);
            let expert = self.net_level == Complexity::Expert;
            match group.filter(|_| expert && a != b) {
                Some(group) => sets.entry((a.min(b), a.max(b), group, true)),
                None => sets.entry((edge.primary(), 0, 0, false)),
            }
            .or_default()
            .push(i);
        }
        for set in sets.into_values() {
            let mut cables: Vec<u32> = set
                .iter()
                .flat_map(|&i| edges[i].cables.iter().copied())
                .collect();
            cables.sort_unstable();
            if cables.len() < 2 {
                continue;
            }
            if set.len() > 1 {
                let speed = set.iter().map(|&i| edges[i].speed).sum();
                for &i in &set {
                    edges[i].speed = speed;
                    for end in [edges[i].a, edges[i].b] {
                        let pair = node(end);
                        if let Some(other) = nodes
                            .iter()
                            .find(|&(&g, &n)| n == pair && g != pair)
                            .map(|(&g, _)| g)
                        {
                            mesh.twins.insert((pair, other));
                        }
                    }
                }
            }
            mesh.bundles.push(cables);
        }
    }

    /// Whether a switch is passing traffic, loops aside.
    pub(super) fn passes(&self, registry: &Registry, campus: &Campus, id: u32) -> bool {
        self.down_for_work(registry, campus) != Some(id)
            && self
                .item(id)
                .is_some_and(|g| !g.health.hung && g.restart == 0)
    }

    pub(super) fn mesh(&self, registry: &Registry, campus: &Campus, power: &PowerFlow) -> Mesh {
        let mut edges = self.net_edges(registry, campus, power);
        let mut mesh = Mesh::default();
        // The two switches of a working pair count as one, by the lower
        // number.
        let nodes = self.pair_nodes(registry, campus, &edges);
        self.join_over_pairs(&mut edges, &nodes, &mut mesh);
        mesh.edges = edges;
        if self.net_level == Complexity::Technician {
            return mesh;
        }
        let logical = self.logical_ways(registry, campus, &mesh, &nodes);
        // The ways between switches that pass traffic, by switch.
        let mut at: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for (i, way) in logical.iter().enumerate() {
            at.entry(way.a).or_default().push(i);
            if way.b != way.a {
                at.entry(way.b).or_default().push(i);
            }
        }
        let members = |node: u32| {
            std::iter::once(node).chain(
                nodes
                    .iter()
                    .filter(move |&(&g, &n)| n == node && g != node)
                    .map(|(&g, _)| g),
            )
        };
        let open: Vec<u32> = at
            .keys()
            .copied()
            .filter(|&n| members(n).any(|g| self.lets_loops_be(registry, g)))
            .collect();
        let mut looped = BTreeSet::new();
        for switch in open {
            if looped.contains(&switch) {
                continue;
            }
            // It is on a ring if the far end of one of its ways can be
            // reached by another.
            let ring = at[&switch].iter().any(|&way| {
                let far = logical[way].other(switch);
                far == switch || joined(&logical, &at, switch, Some(way)).contains(&far)
            });
            if ring {
                looped.extend(joined(&logical, &at, switch, None));
            }
        }
        mesh.looped = looped.iter().flat_map(|&n| members(n)).collect();
        if self.net_level == Complexity::Expert {
            let shut = self.hold_shut(registry, &at, &logical, &looped);
            mesh.blocked
                .extend(shut.into_iter().flat_map(|w| logical[w].parts.clone()));
            for (i, router) in self.unpaired_ways(registry, &mesh.edges) {
                mesh.blocked.insert(i);
                let cables = mesh.edges[i].cables.clone();
                mesh.unpaired
                    .extend(cables.into_iter().map(|c| (c, router)));
            }
        }
        mesh
    }

    /// The ways between switches as spanning tree sees them: a pair is one
    /// switch, cables that work as one are one way, and what joins a pair
    /// within itself is none.
    fn logical_ways(
        &self,
        registry: &Registry,
        campus: &Campus,
        mesh: &Mesh,
        nodes: &BTreeMap<u32, u32>,
    ) -> Vec<Way> {
        let node = |g: u32| nodes.get(&g).copied().unwrap_or(g);
        let mut ways: Vec<Way> = Vec::new();
        let mut seen: BTreeMap<(u32, u32, u32), usize> = BTreeMap::new();
        for (i, edge) in mesh.edges.iter().enumerate() {
            let between = [edge.a, edge.b]
                .iter()
                .all(|&g| self.is_bridge(registry, g) && self.passes(registry, campus, g));
            let (a, b) = (node(edge.a), node(edge.b));
            let within = edge.a != edge.b && a == b;
            if !between || within {
                continue;
            }
            let bundle = mesh
                .bundles
                .iter()
                .find(|b| b.contains(&edge.primary()))
                .map_or_else(|| edge.primary(), |b| b[0]);
            let key = (a.min(b), a.max(b), bundle);
            if let Some(&way) = seen.get(&key) {
                ways[way].parts.push(i);
            } else {
                seen.insert(key, ways.len());
                ways.push(Way {
                    a,
                    b,
                    speed: edge.speed,
                    parts: vec![i],
                });
            }
        }
        ways
    }

    /// Where a root has been chosen, the ways to shut that are not on the
    /// cheapest way to it.
    fn hold_shut(
        &self,
        registry: &Registry,
        at: &BTreeMap<u32, Vec<usize>>,
        ways: &[Way],
        looped: &BTreeSet<u32>,
    ) -> Vec<usize> {
        let mut shut = Vec::new();
        let mut settled: BTreeSet<u32> = BTreeSet::new();
        for &root in at.keys() {
            let chosen = self.item(root).is_some_and(|g| g.tree_root && !g.tree_off)
                && self.spanning_tree(registry, root) != Some(SpanningTree::None);
            // Of two chosen roots that are joined, the lower number wins.
            if !chosen || settled.contains(&root) || looped.contains(&root) {
                continue;
            }
            let mut tree = BTreeSet::new();
            let mut reached = BTreeSet::new();
            // The cheapest first: negated, as the heap gives the most first.
            let mut next = BinaryHeap::from([(0i64, 0i64, root, None::<usize>)]);
            while let Some((cost, _, switch, by)) = next.pop() {
                if !reached.insert(switch) {
                    continue;
                }
                tree.extend(by);
                for &way in &at[&switch] {
                    let far = ways[way].other(switch);
                    if !reached.contains(&far) {
                        // A faster way costs less, as in the real thing.
                        let step = i64::from((20_000_000 / ways[way].speed.max(1)).max(1));
                        next.push((cost - step, -i64::from(far), far, Some(way)));
                    }
                }
            }
            for &switch in &reached {
                shut.extend(at[&switch].iter().filter(|way| !tree.contains(way)));
            }
            settled.extend(reached);
        }
        shut
    }

    /// The switches that a loop has taken down.
    pub fn looped(&self, registry: &Registry, campus: &Campus, power: &PowerFlow) -> BTreeSet<u32> {
        self.mesh(registry, campus, power).looped
    }

    /// One minute: switches with the classic spanning tree that have lost the
    /// way they used take a while over another, and so do those whose router
    /// has failed.
    pub(crate) fn step_trees(&mut self, registry: &Registry, campus: &Campus) {
        let new: Vec<u32> = if self.net_level == Complexity::Technician {
            Vec::new()
        } else {
            self.gear()
                .filter(|&(id, g)| {
                    g.installed && !self.loops_excused(id) && self.is_bridge(registry, id)
                })
                .map(|(id, _)| id)
                .collect()
        };
        let slow: Vec<u32> = new
            .iter()
            .copied()
            .filter(|&id| {
                let off = self.net_level == Complexity::Expert
                    && self.item(id).is_some_and(|g| g.tree_off);
                !off && self.spanning_tree(registry, id) == Some(SpanningTree::Classic)
            })
            .collect();
        self.ways.retain(|id, _| slow.contains(id));
        self.gateways.retain(|id, _| new.contains(id));
        // With one cable there has never been another to take, unless one
        // has just gone.
        let spare = slow.iter().any(|&id| {
            let on_it = |end: End| matches!(end, End::Net { gear, .. } if gear == id);
            let cables = self.links().filter(|(_, l)| on_it(l.a) || on_it(l.b));
            self.ways.contains_key(&id) || cables.count() > 1
        });
        // With one router there is none to take over.
        let routers = self
            .gear()
            .filter(|&(id, g)| g.installed && self.is_router(registry, id))
            .count();
        let second = !new.is_empty() && (routers > 1 || !self.gateways.is_empty());
        if !(spare || second) {
            return;
        }
        let power = self.power_flow(registry, campus);
        let network = self.network(registry, campus, &power);
        if second {
            let running = |id| power.running(id);
            self.step_gateways(registry, campus, &network, &running, &new);
        }
        if !spare {
            return;
        }
        for id in slow {
            let Some(&(cable, _)) = network.toward.get(&id) else {
                continue;
            };
            let Some(old) = self.ways.insert(id, cable) else {
                continue;
            };
            // Cables that work as one stand in for each other at once.
            let group = |c: u32| self.link(c).and_then(|l| l.group);
            let same = self.net_level == Complexity::Expert
                && group(old).is_some()
                && group(old) == group(cable);
            if old == cable || same || self.way_stands(&network, id, old) {
                continue;
            }
            if let Some(gear) = self.gear.get_mut(&id) {
                gear.settling = SETTLE_MINUTES;
            }
        }
    }

    /// Whether a way that was used could still be.
    fn way_stands(&self, network: &Network, gear: u32, cable: u32) -> bool {
        let Some(link) = self.link(cable) else {
            return false;
        };
        let far = match (link.a, link.b) {
            (End::Net { gear: a, .. }, other) if a == gear => other,
            (other, _) => other,
        };
        network.links.contains_key(&cable)
            && match far {
                End::Net { gear, .. } => network.online.contains_key(&gear),
                _ => true,
            }
    }

    /// What a server or switch could not stay online without: nearest first,
    /// then the provider if every line in reach is of one.
    pub fn single_points(
        &self,
        registry: &Registry,
        campus: &Campus,
        power: &PowerFlow,
        network: &Network,
        gear: u32,
    ) -> Vec<Single> {
        if !network.online.contains_key(&gear) {
            return Vec::new();
        }
        let edges = self.net_edges(registry, campus, power);
        // Cables to the lines: the equipment, the cable and the provider.
        let lines: Vec<(u32, u32, &Id)> = self
            .links()
            .filter(|(id, _)| network.links.contains_key(id))
            .filter_map(|(id, link)| {
                let (End::Net { gear, .. }, End::Uplink { hookup, .. }) = (link.a, link.b) else {
                    return None;
                };
                let active = campus.hookup(hookup)?.active.as_ref()?;
                let plan = registry.utility_plan.get(&active.plan)?;
                Some((gear, id, &plan.spec.provider))
            })
            .collect();
        let reaches = |without: &Single| {
            let mut seen = BTreeSet::from([gear]);
            let mut next = vec![gear];
            while let Some(at) = next.pop() {
                let way_out = lines.iter().any(|&(on, cable, provider)| {
                    on == at
                        && *without != Single::Cable(cable)
                        && !matches!(without, Single::Provider(p) if p == provider)
                        && (!self.needs_router(gear) || self.is_router(registry, at))
                });
                if way_out {
                    return true;
                }
                if at != gear && !self.item(at).is_some_and(|g| g.kind.is_switch()) {
                    continue;
                }
                for edge in &edges {
                    if edge.a != at && edge.b != at {
                        continue;
                    }
                    let far = edge.other(at);
                    // A group stays up without any one of its cables.
                    let cut = matches!(without, Single::Cable(c)
                        if edge.cables.len() == 1 && edge.primary() == *c);
                    if !cut
                        && *without != Single::Device(far)
                        && self.passes(registry, campus, far)
                        && !network.looped.contains(&far)
                        && seen.insert(far)
                    {
                        next.push(far);
                    }
                }
            }
            false
        };
        let mut found = Vec::new();
        let mut at = gear;
        while let Some(&(cable, parent)) = network.toward.get(&at) {
            let single = Single::Cable(cable);
            if !reaches(&single) {
                found.push(single);
            }
            let Some(parent) = parent else {
                break;
            };
            let single = Single::Device(parent);
            if !reaches(&single) {
                found.push(single);
            }
            at = parent;
        }
        let mut providers: Vec<&Id> = lines.iter().map(|l| l.2).collect();
        providers.sort();
        providers.dedup();
        for provider in providers {
            let single = Single::Provider(provider.clone());
            if !reaches(&single) {
                found.push(single);
            }
        }
        found
    }

    /// Whether these cables can work as one: two to eight of them, between
    /// the same two servers or switches, in at one speed.
    fn check_group(&self, registry: &Registry, campus: &Campus, links: &[u32]) -> Result<(), E> {
        let apart: BTreeSet<u32> = links.iter().copied().collect();
        require(
            (2..=MAX_GROUP).contains(&links.len()) && apart.len() == links.len(),
            E::GroupSize,
        )?;
        let mut shared = None;
        for &id in links {
            let link = self.link(id).ok_or(E::UnknownLink)?;
            require(link.group.is_none(), E::AlreadyGrouped)?;
            let (End::Net { gear: a, .. }, End::Net { gear: b, .. }) = (link.a, link.b) else {
                return Err(E::GroupApart);
            };
            let medium = registry.cable.get(&link.cable).map(|c| c.spec.item.medium);
            require(
                a != b && !matches!(medium, None | Some(Medium::Cord)),
                E::GroupApart,
            )?;
            let speed = self.link_speed(registry, campus, link);
            let (x, y) = self.group_ends(registry, link).ok_or(E::GroupApart)?;
            let this = (x, y, speed);
            require(*shared.get_or_insert(this) == this, E::GroupApart)?;
        }
        Ok(())
    }

    pub(crate) fn group_cables(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        links: &[u32],
    ) -> Result<(), E> {
        require(self.net_level == Complexity::Expert, E::NetworkNotExpert)?;
        self.check_group(registry, campus, links)?;
        let number = links.iter().copied().min().ok_or(E::GroupSize)?;
        // A group left with one cable may still bear the number.
        for link in self.links.values_mut().filter(|l| l.group == Some(number)) {
            link.group = None;
        }
        for &id in links {
            if let Some(link) = self.links.get_mut(&id) {
                link.group = Some(number);
            }
        }
        Ok(())
    }

    pub(crate) fn ungroup_cables(&mut self, links: &[u32]) -> Result<(), E> {
        require(self.net_level == Complexity::Expert, E::NetworkNotExpert)?;
        let groups: BTreeSet<u32> = links
            .iter()
            .filter_map(|&id| self.link(id)?.group)
            .collect();
        require(!groups.is_empty(), E::NothingToDo)?;
        for link in self.links.values_mut() {
            if link.group.is_some_and(|g| groups.contains(&g)) {
                link.group = None;
            }
        }
        Ok(())
    }

    pub(crate) fn set_spanning_tree(
        &mut self,
        registry: &Registry,
        gear: u32,
        on: bool,
    ) -> Result<(), E> {
        require(self.net_level == Complexity::Expert, E::NetworkNotExpert)?;
        let tree = self.spanning_tree(registry, gear);
        require(
            matches!(tree, Some(SpanningTree::Classic | SpanningTree::Rapid)),
            E::NoSpanningTree,
        )?;
        let item = self.gear.get_mut(&gear).ok_or(E::NoSuchGear)?;
        require(item.tree_off == on, E::NothingToDo)?;
        item.tree_off = !on;
        item.tree_root &= on;
        Ok(())
    }

    pub(crate) fn set_root_switch(
        &mut self,
        registry: &Registry,
        gear: u32,
        root: bool,
    ) -> Result<(), E> {
        require(self.net_level == Complexity::Expert, E::NetworkNotExpert)?;
        let tree = self.spanning_tree(registry, gear);
        let item = self.item(gear).ok_or(E::NoSuchGear)?;
        require(
            matches!(tree, Some(SpanningTree::Classic | SpanningTree::Rapid)) && !item.tree_off,
            E::NoSpanningTree,
        )?;
        require(item.tree_root != root, E::NothingToDo)?;
        if root {
            // One root to a network: the others joined to it give it up.
            let mut seen = BTreeSet::from([gear]);
            let mut next = vec![gear];
            while let Some(at) = next.pop() {
                for link in self.links.values() {
                    let (End::Net { gear: a, .. }, End::Net { gear: b, .. }) = (link.a, link.b)
                    else {
                        continue;
                    };
                    for (near, far) in [(a, b), (b, a)] {
                        if near == at && self.is_bridge(registry, far) && seen.insert(far) {
                            next.push(far);
                        }
                    }
                }
            }
            for other in seen {
                if let Some(item) = self.gear.get_mut(&other) {
                    item.tree_root = false;
                }
            }
        }
        if let Some(item) = self.gear.get_mut(&gear) {
            item.tree_root = root;
        }
        Ok(())
    }
}

/// The switches that can be reached from one, not going by `without`.
fn joined(
    edges: &[Way],
    at: &BTreeMap<u32, Vec<usize>>,
    from: u32,
    without: Option<usize>,
) -> BTreeSet<u32> {
    let mut seen = BTreeSet::from([from]);
    let mut next = vec![from];
    while let Some(switch) = next.pop() {
        for &way in at.get(&switch).map_or(&[][..], Vec::as_slice) {
            let far = edges[way].other(switch);
            if Some(way) != without && seen.insert(far) {
                next.push(far);
            }
        }
    }
    seen
}

fn require(ok: bool, error: E) -> Result<(), E> {
    if ok { Ok(()) } else { Err(error) }
}
