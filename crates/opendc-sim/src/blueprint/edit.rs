//! Changing a blueprint where it lies, and what it takes to build one.

use std::collections::BTreeMap;

use opendc_data::{Id, Registry};

use super::{Blueprint, BlueprintEnd, BlueprintGear, Spot};
use crate::plant::{Kind, Place, Plant, assembled};
use crate::server::{Goods, report};
use crate::{GameState, Money};

/// One line of what a blueprint is made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Needed {
    /// A server's design stands for the server.
    pub goods: Goods,
    /// What servers of the design are called in the blueprint.
    pub name: Option<String>,
    pub count: u32,
    /// How many of them the store has.
    pub stored: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlueprintNeeds {
    /// Racks first, then what goes in them.
    pub equipment: Vec<Needed>,
    /// Cables, modules and breakers. How long each cable has to be is only
    /// known once there is somewhere to put it, so lengths are left out.
    pub supplies: Vec<Needed>,
    /// What all of it costs to order, cables without their length.
    pub price: Money,
    /// What its servers and switches draw, idle and at the most.
    pub idle_w: u32,
    pub max_w: u32,
}

impl Blueprint {
    /// Takes something out of a rack, with its cables.
    pub fn remove_unit(&mut self, rack: usize, spot: Spot) {
        let Some(held) = self.racks.get_mut(rack) else {
            return;
        };
        held.units.retain(|u| u.spot != spot);
        let gone = super::UnitAt {
            rack: u16::try_from(rack).unwrap_or(u16::MAX),
            spot,
        };
        for unit in self.racks.iter_mut().flat_map(|r| &mut r.units) {
            if unit.paired == Some(gone) {
                unit.paired = None;
            }
        }
        let on = |end: &BlueprintEnd| {
            matches!(end, BlueprintEnd::Here { rack: r, spot: s, .. }
                if usize::from(*r) == rack && *s == spot)
        };
        self.cables.retain(|c| !on(&c.a) && !on(&c.b));
    }

    /// Takes a whole rack away, with what is in it. The last one stays,
    /// unless there is an area besides.
    pub fn remove_rack(&mut self, rack: usize) {
        if rack >= self.racks.len() || (self.racks.len() == 1 && !self.is_area()) {
            return;
        }
        let spots: Vec<Spot> = self.racks[rack].units.iter().map(|u| u.spot).collect();
        for spot in spots {
            self.remove_unit(rack, spot);
        }
        self.racks.remove(rack);
        for unit in self.racks.iter_mut().flat_map(|r| &mut r.units) {
            if let Some(partner) = &mut unit.paired
                && usize::from(partner.rack) > rack
            {
                partner.rack -= 1;
            }
        }
        for cable in &mut self.cables {
            for end in [&mut cable.a, &mut cable.b] {
                if let BlueprintEnd::Here { rack: r, .. } = end
                    && usize::from(*r) > rack
                {
                    *r -= 1;
                }
            }
        }
        // An area keeps everything where it is.
        if self.is_area() {
            return;
        }
        // Measured from the first, wherever that now is.
        let (x, y) = (self.racks[0].x, self.racks[0].y);
        for held in &mut self.racks {
            held.x -= x;
            held.y -= y;
        }
    }

    /// Puts something else where something is. Its cables stay, to be fitted
    /// to what is there now. Returns whether there is room for it.
    pub fn swap_unit(
        &mut self,
        registry: &Registry,
        rack: usize,
        spot: Spot,
        gear: BlueprintGear,
    ) -> bool {
        if let Spot::Unit(unit) = spot {
            let height = Plant::height_of_kind(registry, &gear.kind());
            if u16::from(height) > self.room_for(registry, rack, unit) {
                return false;
            }
        }
        let held = self.racks.get_mut(rack);
        let Some(found) = held.and_then(|r| r.units.iter_mut().find(|u| u.spot == spot)) else {
            return false;
        };
        found.gear = gear;
        true
    }
}

fn add(list: &mut Vec<Needed>, goods: Goods, name: Option<&str>) {
    match list.iter_mut().find(|n| n.goods == goods) {
        Some(found) => found.count += 1,
        None => list.push(Needed {
            goods,
            name: name.map(str::to_owned),
            count: 1,
            stored: 0,
        }),
    }
}

fn whole(part: &Id) -> Goods {
    Goods::Part {
        part: part.clone(),
        length_m: 0,
    }
}

impl GameState {
    /// What a blueprint is made of, how much of that is in the store, and
    /// what it comes to.
    pub fn blueprint_needs(&self, registry: &Registry, blueprint: &Blueprint) -> BlueprintNeeds {
        let mut needs = BlueprintNeeds::default();
        for rack in &blueprint.racks {
            add(&mut needs.equipment, whole(&rack.part), None);
        }
        for (_, unit) in blueprint.units() {
            match &unit.gear {
                BlueprintGear::Server { name, design } => {
                    let figures = report(registry, design).figures;
                    needs.idle_w += figures.idle_w;
                    needs.max_w += figures.wall_w;
                    let goods = Goods::Server(design.clone());
                    add(&mut needs.equipment, goods, Some(name));
                }
                BlueprintGear::Switch(part) => {
                    if let Some(switch) = registry.switch.get(part) {
                        needs.idle_w += u32::from(switch.spec.item.idle_w);
                        needs.max_w += u32::from(switch.spec.item.max_w);
                    }
                    add(&mut needs.equipment, whole(part), None);
                }
                BlueprintGear::Pdu(part) => add(&mut needs.equipment, whole(part), None),
                BlueprintGear::Chassis(design) => {
                    if let Some(spec) = assembled(registry, &design.build) {
                        needs.idle_w += u32::from(spec.idle_w);
                        needs.max_w += u32::from(spec.max_w);
                    }
                    let goods = Goods::Chassis(design.clone());
                    add(&mut needs.equipment, goods, None);
                }
            }
        }
        for cable in &blueprint.cables {
            for part in [&cable.cable].into_iter().chain(&cable.modules) {
                add(&mut needs.supplies, whole(part), None);
            }
            if let Some(breaker) = &cable.breaker {
                add(&mut needs.supplies, whole(breaker), None);
            }
        }
        for needed in &mut needs.equipment {
            let stored = self
                .plant()
                .gear()
                .filter(|(_, g)| g.place == Place::Store && is_one_of(&needed.goods, &g.kind))
                .count();
            needed.stored = u32::try_from(stored).unwrap_or(u32::MAX);
        }
        let mut spares = BTreeMap::<&Id, u32>::new();
        for (stock, count) in self.plant().spares() {
            *spares.entry(&stock.part).or_default() += count;
        }
        for needed in &mut needs.supplies {
            if let Goods::Part { part, .. } = &needed.goods {
                needed.stored = spares.get(part).copied().unwrap_or(0);
            }
        }
        for needed in needs.equipment.iter().chain(&needs.supplies) {
            if let Some(each) = self.shop().goods_price(registry, &needed.goods) {
                let all = Money::from_cents(each.cents().saturating_mul(needed.count.into()));
                needs.price = needs.price.plus(all);
            }
        }
        needs
    }
}

fn is_one_of(goods: &Goods, kind: &Kind) -> bool {
    match (goods, kind) {
        (Goods::Server(design), Kind::Server { design: other, .. }) => **design == *other,
        (Goods::Part { part, .. }, kind) => kind.part() == Some(part),
        _ => false,
    }
}
