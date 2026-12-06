//! Everything a player can do to the game state.

use std::fmt;

use opendc_data::defs::{RaidLevel, TrayCarries, TrayMount};
use opendc_data::geom::{Edge, Rect, Tile};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use crate::blueprint::BlueprintPlacement;
use crate::business::{
    Assignee, Business, DriveCare, Oversell, PlanTerms, Priority, Rule as MaintenanceRule, Shift,
};
use crate::campus::Campus;
use crate::moves::MoveRequest;
use crate::plant::{
    CableChange, Every, Job, LinkSpec, Look, MAX_GEAR, MoveReport, NetBuild, NetDesign, Place,
    Placement, Plant, RoomClimate, RunMode, SaleItem, Stock, Subnet, Trade, Trunk, VlanPurpose,
    beyond,
};
use crate::server::Slot;
use crate::server::{self, ArraySetup, Design, SaleLine, Shop};
use crate::{Complexity, GameState, Levels, Money, ScriptAction, Skill};

pub const MAX_NAME_CHARS: usize = 40;
/// Things sold by one command.
pub const MAX_SALE_ITEMS: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// A name, color, tag or note. It changes nothing in the simulation.
    Style(crate::style::StyleChange),
    RenameCompany {
        name: String,
    },
    /// Buys land in a city and lays out a new site there. The site is not
    /// switched to.
    BuySite {
        place: Id,
        name: String,
    },
    /// Puts another of the company's sites on view.
    SwitchSite {
        site: u32,
    },
    /// Puts in a line between two sites, for replication and failover.
    LinkSites {
        a: u32,
        b: u32,
    },
    UnlinkSites {
        a: u32,
        b: u32,
    },
    /// Sends a member of staff to another site.
    TransferStaff {
        employee: u32,
        to: u32,
    },
    /// Ships spare parts from the store to another site's.
    ShipSpares {
        part: Id,
        length_m: u16,
        count: u32,
        to: u32,
    },
    /// Insures the site on view by a policy, or by none.
    SetInsurance {
        policy: Option<Id>,
    },
    /// Builds protection against a kind of disaster at the site on view.
    BuildSafeguard {
        safeguard: Id,
    },
    /// Stops paying to keep a safeguard.
    RemoveSafeguard {
        safeguard: Id,
    },
    TakeLoan {
        amount: Money,
    },
    RepayLoan {
        amount: Money,
    },
    /// Buys every tile in the area that is not yet owned.
    BuyLand {
        area: Rect,
    },
    SellLand {
        area: Rect,
    },
    LayFloor {
        area: Rect,
        kind: Id,
    },
    RemoveFloor {
        area: Rect,
    },
    /// Builds walls or doors.
    BuildWalls {
        edges: Vec<Edge>,
        kind: Id,
    },
    RemoveWalls {
        edges: Vec<Edge>,
    },
    LayTrays {
        tiles: Vec<Tile>,
        kind: Id,
    },
    RemoveTrays {
        tiles: Vec<Tile>,
        mount: TrayMount,
        carries: TrayCarries,
    },
    /// Has a provider connect the building through an outer wall.
    OrderHookup {
        plan: Id,
        edge: Edge,
        express: bool,
    },
    ChangeHookup {
        hookup: u32,
        plan: Id,
        express: bool,
    },
    CancelHookupChange {
        hookup: u32,
    },
    /// Saves a new server design, or replaces a saved one.
    SaveDesign {
        number: Option<u32>,
        name: String,
        design: Design,
    },
    DeleteDesign {
        number: u32,
    },
    /// Gives a rack a name of the player's own. An empty name goes back to
    /// its number.
    RenameRack {
        rack: u32,
        name: String,
    },
    /// Buys servers, to be put together and delivered.
    OrderServers {
        name: String,
        design: Design,
        count: u8,
    },
    CancelOrder {
        number: u32,
    },
    /// Buys equipment, cables, modules or breakers ready-made.
    OrderParts {
        part: Id,
        /// For cable, the length. Otherwise zero.
        length_m: u16,
        count: u16,
    },
    /// Has the technician put equipment from the store in place, as one job.
    Install {
        items: Vec<Placement>,
    },
    /// Takes equipment back to the store, with its cables.
    Remove {
        gear: Vec<u32>,
    },
    /// Has the technician run cables, as one job. Missing parts are ordered.
    Connect {
        links: Vec<LinkSpec>,
    },
    Disconnect {
        links: Vec<u32>,
    },
    /// Resets a tripped circuit breaker, which switches it on.
    ResetBreaker {
        link: u32,
    },
    SwitchBreaker {
        link: u32,
        on: bool,
    },
    /// Resets a panel's tripped main breaker.
    ResetMain {
        panel: u32,
    },
    /// Runs a server, a switch or a whole rack flat out, or stops.
    SetLoadTest {
        gear: u32,
        on: bool,
    },
    LayShelving {
        tiles: Vec<Tile>,
        kind: Id,
        /// Whether it runs along y rather than along x. Scripts may leave it
        /// out.
        #[serde(default)]
        along_y: bool,
    },
    RemoveShelving {
        tiles: Vec<Tile>,
    },
    /// Removes a connection, or cancels one that is still being installed.
    /// Moves where a connection enters the building.
    MoveHookup {
        hookup: u32,
        edge: Edge,
    },
    RemoveHookup {
        hookup: u32,
    },
    /// Starts a pool of servers that will run one operating system.
    CreatePool {
        name: String,
        system: Id,
    },
    RenamePool {
        pool: u32,
        name: String,
    },
    DeletePool {
        pool: u32,
    },
    SetOversell {
        pool: u32,
        oversell: Oversell,
    },
    /// Sets how the drives of a pool's servers are joined. Nobody may be on
    /// them.
    SetPoolStorage {
        pool: u32,
        #[serde(default)]
        raid: Option<RaidLevel>,
        #[serde(default)]
        hot_spare: bool,
    },
    /// Chooses the arrays of one server's drives. Nobody may be on it. An
    /// empty list leaves every drive to the pool's way.
    SetServerArrays {
        gear: u32,
        #[serde(default)]
        arrays: Vec<ArraySetup>,
    },
    /// Asks the technician to change a working drive for the best spare of
    /// its kind.
    ReplaceDrive {
        gear: u32,
        slot: Slot,
    },
    /// Throws a spare drive away, by its place among those of its kind.
    DiscardDrive {
        part: Id,
        index: u32,
    },
    /// Sets when a drive counts as worn, and whether the technician changes
    /// such drives unasked.
    SetDriveCare {
        care: DriveCare,
    },
    /// Puts a server in a pool, or takes it out of the one it is in.
    AssignServer {
        gear: u32,
        pool: Option<u32>,
    },
    /// Saves a new plan, or changes one.
    SavePlan {
        number: Option<u32>,
        terms: Box<PlanTerms>,
        /// Whether those who have the plan go on paying what they did.
        keep_old_prices: bool,
    },
    DeletePlan {
        plan: u32,
    },
    /// Accepts or declines an order that waits for approval.
    AnswerRequest {
        client: u32,
        accept: bool,
    },
    /// Ends a client's service.
    DropClient {
        client: u32,
    },
    SetTicketPriority {
        kind: Id,
        priority: Priority,
    },
    /// Buys or drops the tools that see to a kind of ticket by themselves.
    SetAutomation {
        kind: Id,
        on: bool,
    },
    /// Offers a rack's free space for colocation, or stops.
    SetColoRack {
        rack: u32,
        on: bool,
    },
    /// Answers a support ticket by hand, with one of its three answers
    /// counted from zero.
    AnswerTicket {
        ticket: u32,
        choice: u8,
    },
    /// Stands the company desk down so that tickets wait to be answered by
    /// hand, or puts it back to work. Hired desks carry on either way.
    SetDeskByHand {
        on: bool,
    },
    /// Takes a job on as posted, to run in a pool, perhaps with a copy of
    /// everything in another one. A renewal carries on where it is.
    AcceptOffer {
        offer: u32,
        pool: u32,
        #[serde(default)]
        backup: bool,
    },
    /// Bids for a job, in percent of its guide price.
    BidOffer {
        offer: u32,
        percent: u16,
        pool: u32,
        #[serde(default)]
        backup: bool,
    },
    /// Turns a job away, or takes a bid back.
    DeclineOffer {
        offer: u32,
    },
    /// Walks away from a contract, at a price.
    CancelContract {
        contract: u32,
    },
    /// Takes someone on.
    Hire {
        role: Id,
    },
    /// Sells things out of the store. A buyer collects them a day or two
    /// later, and pays then.
    Sell {
        items: Vec<SaleItem>,
    },
    /// Starts work on a research project in the lab, or takes up one that was
    /// stopped. The fee is paid the first time.
    StartResearch {
        project: Id,
    },
    /// Takes a project off the lab's benches. The work done is kept.
    StopResearch {
        project: Id,
    },
    /// Sets the daily advertising budget, in whole units, aimed at a kind of
    /// client. Nothing stops it.
    SetAdBudget {
        segment: Id,
        daily: u32,
    },
    /// Marks the room with this tile as the lobby, or none at all.
    SetLobby {
        tile: Option<Tile>,
    },
    /// Takes a loan the bank offers, by its id.
    TakeBankLoan {
        offer: Id,
    },
    /// Pays off a bank loan at once.
    RepayBankLoan {
        offer: Id,
    },
    /// Offers a client who left a discount, in percent, to come back.
    WinBack {
        number: u32,
        discount: u8,
    },
    /// Lets someone go, by their number.
    Dismiss {
        number: u32,
    },
    /// Keeps at least this many of a part in the store (zero stops it), from the
    /// Engineer level of chores.
    SetSpareFloor {
        part: Id,
        least: u16,
    },
    /// Sends new orders by rush delivery, or by the usual, from the Engineer
    /// level of chores.
    SetRush {
        rush: bool,
    },
    /// Moves someone to another shift.
    SetShift {
        number: u32,
        shift: Shift,
    },
    /// Lets someone work outside their shift, at overtime pay.
    SetOnCall {
        number: u32,
        on_call: bool,
    },
    /// Sends someone on a course in a trade, for a fee.
    SendOnCourse {
        number: u32,
        trade: Trade,
    },
    /// Takes on one of the week's candidates, by slot.
    HireCandidate {
        week: u32,
        slot: u8,
    },
    /// Cuts out an area and moves it, a rack at a time, once its new place is
    /// built.
    MoveArea {
        request: Box<MoveRequest>,
    },
    /// Calls off what of a move has not been done.
    CancelMove {
        number: u32,
    },
    /// Moves equipment that is in place. A rack goes with what is in it, and
    /// cables follow where they can.
    Move {
        gear: u32,
        place: Place,
    },
    /// Cuts off a client who is behind with payment, or brings them back.
    SuspendClient {
        client: u32,
        suspend: bool,
    },
    /// Buys, changes or drops cutting late clients off by itself after so
    /// many months.
    SetAutoSuspend {
        months: Option<u8>,
    },
    /// Orders diesel for the tanks.
    OrderFuel {
        litres: u32,
    },
    /// Has the tanks filled whenever they are below a percentage, or not.
    SetFuelTopUp {
        below: Option<u8>,
    },
    /// Sends the technician to service, test or repair a piece of the power
    /// gear.
    OrderUpkeep {
        gear: u32,
        job: Job,
    },
    /// How often our own technician checks it.
    SetChecks {
        gear: u32,
        every: Every,
    },
    /// Has a cooling unit run, stand by or stay off.
    SetRunMode {
        gear: u32,
        mode: RunMode,
    },
    /// Has the units of the room that a tile is in take turns at resting.
    SetRotation {
        tile: Tile,
        on: bool,
    },
    /// How often our own technician services it.
    SetUpkeep {
        gear: u32,
        every: Every,
    },
    /// Takes out or ends a service contract on it.
    SetServiceContract {
        gear: u32,
        on: bool,
    },
    /// Has a new cable put in where one is.
    ReplaceCable {
        link: u32,
    },
    /// Has the technician test a cable.
    TestCable {
        link: u32,
    },
    /// Moves a circuit's breaker to other pole spaces.
    MoveCircuit {
        link: u32,
        slot: u8,
    },
    /// Changes how much is looked after by hand.
    SetComplexity {
        complexity: Complexity,
    },
    /// Brings all equipment bought before routers were needed under the newer
    /// rules, for good.
    AdoptNetworkRules,
    /// Saves a new design of a modular switch or router, or replaces one.
    SaveNetDesign {
        number: Option<u32>,
        name: String,
        design: Box<NetDesign>,
    },
    DeleteNetDesign {
        number: u32,
    },
    /// Buys modular switches or routers, to be put together and delivered.
    OrderChassis {
        design: Box<NetDesign>,
        count: u8,
    },
    /// Has the technician change the modules of one that is in place. Modules
    /// that are not spare are ordered.
    RefitChassis {
        gear: u32,
        build: Box<NetBuild>,
    },
    CancelRefit {
        gear: u32,
    },
    /// Changes the operating system of a router or modular device. None is
    /// its maker's own.
    /// Puts matching cables between the same two switches or servers into
    /// one aggregation group, at the expert level of the network.
    GroupCables {
        links: Vec<u32>,
    },
    /// Breaks up the groups that these cables are in.
    UngroupCables {
        links: Vec<u32>,
    },
    /// Turns a switch's spanning tree off or on, at the expert level.
    SetSpanningTree {
        gear: u32,
        on: bool,
    },
    /// Makes a switch the root of its spanning tree, or leaves the choice to
    /// the switches again, at the expert level.
    SetRootSwitch {
        gear: u32,
        root: bool,
    },
    /// Makes two switches or two routers a pair, at the expert level of the
    /// network.
    PairDevices {
        a: u32,
        b: u32,
    },
    /// Ends the pair that a switch or router is in.
    UnpairDevice {
        gear: u32,
    },
    /// Makes a VLAN, with a number from the company-wide list.
    CreateVlan {
        number: u16,
        name: String,
        purpose: VlanPurpose,
    },
    RenameVlan {
        number: u16,
        name: String,
    },
    DeleteVlan {
        number: u16,
    },
    /// Puts a port of a switch or router in a VLAN, or none for the shared one.
    SetPortVlan {
        gear: u32,
        port: u16,
        vlan: Option<u16>,
    },
    /// Sets what a cable between switches carries, or lets it carry all.
    SetTrunk {
        link: u32,
        trunk: Option<Trunk>,
    },
    /// Puts a client who is kept apart in a VLAN, or none for the shared one.
    SetClientVlan {
        client: u32,
        vlan: Option<u16>,
    },
    /// Gives a VLAN a block of addresses, or none to have them given out of
    /// sight.
    SetVlanRange {
        vlan: u16,
        range: Option<Subnet>,
    },
    /// Switches on, or off, the filtering of attacks on a client, for a fee.
    SetFiltered {
        client: u32,
        on: bool,
    },
    /// Cuts a client's address off the internet while it is attacked.
    SetNullRoute {
        client: u32,
        on: bool,
    },
    /// Closes the holes found in a switch's or router's software, which
    /// restarts it.
    PatchDevice {
        gear: u32,
    },
    /// How orders from new clients are answered, for the whole game.
    SetApproval {
        approval: crate::business::Approval,
    },
    /// When the nightly backup jobs start, at the expert level of the network.
    SetBackupHour {
        hour: u8,
    },
    SetNetOs {
        gear: u32,
        os: Option<Id>,
    },
    /// Changes the level of one part of the game.
    SetLevel {
        skill: Skill,
        level: Complexity,
    },
    /// Closes a rack's empty spaces with blanking panels, or takes them out.
    SetBlanking {
        rack: u32,
        fitted: bool,
    },
    /// Fits a manifold or a rear door to a rack, or takes it off.
    SetRackWater {
        rack: u32,
        part: Option<Id>,
    },
    /// Sets the temperature and humidity of the room that a tile is in.
    SetRoomClimate {
        tile: Tile,
        climate: RoomClimate,
    },
    /// Has new cables put in where some are, as one job.
    ReplaceCables {
        links: Vec<u32>,
    },
    /// Changes cables as one job, all of it or none. A cable that another is
    /// to replace stays in until the technician changes over to the new one.
    Recable {
        changes: Vec<CableChange>,
    },
    /// Starts a new plan of the site.
    NewSitePlan {
        name: String,
    },
    RenameSitePlan {
        plan: u32,
        name: String,
    },
    DeleteSitePlan {
        plan: u32,
    },
    /// Makes a change to a plan instead of to the site. Nothing is built,
    /// bought or touched.
    PlanEdit {
        plan: u32,
        edit: Box<Command>,
    },
    /// Takes changes out of a plan, with whatever cannot be made without them.
    Unplan {
        plan: u32,
        items: Vec<u32>,
    },
    /// Has changes of a plan carried out, with whatever they need first. With
    /// none named, all of it.
    CarryOut {
        plan: u32,
        items: Vec<u32>,
        /// Equipment is not touched until all of it has been delivered.
        together: bool,
    },
    /// Puts a blueprint down: into a plan, or into a new one. With `carry` it
    /// is carried out at once, everything together or each thing as it can be.
    PlaceBlueprint {
        placement: Box<BlueprintPlacement>,
        plan: Option<u32>,
        carry: Option<bool>,
    },
    /// Stops carrying a plan out. What is left stays planned.
    HoldPlan {
        plan: u32,
    },
    /// Something a mod's script asked for.
    Script {
        module: String,
        action: ScriptAction,
    },
    /// Gives a router or firewall its own rule list, or with none has it
    /// follow the automatic one.
    SetRules {
        gear: u32,
        rules: Option<Vec<crate::plant::Rule>>,
    },
    /// At the expert level, sets the part of a VLAN's block that is handed
    /// out by itself: its first and last address. None hands out all of it.
    SetDhcpPool {
        vlan: u16,
        pool: Option<(u32, u32)>,
    },
    /// At the expert level, gives a machine an address by hand, or with none
    /// has it take one from its VLAN's pool.
    SetStaticAddress {
        gear: u32,
        address: Option<u32>,
    },
    /// Gives a kind of ticket to a person or a team first, or to anyone.
    PinTickets {
        kind: Id,
        to: Assignee,
    },
    /// Makes a maintenance plan, or changes one, from the Engineer level of
    /// chores.
    SaveMaintenancePlan {
        number: Option<u32>,
        rule: MaintenanceRule,
    },
    DeleteMaintenancePlan {
        number: u32,
    },
    /// Makes maintenance plans out of the schedules that equipment has of its
    /// own.
    ImportUpkeepSchedules,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommandError {
    InvalidName,
    UnknownPlace,
    UnknownSite,
    TooManySites,
    BadColor,
    TooManyNotes,
    UnknownNote,
    AmountNotPositive,
    OverLoanLimit,
    OverRepayment,
    NotEnoughCash,
    NotForTheDesk,
    NothingToDo,
    /// Something now online would be left without a way there.
    WouldGoOffline,
    /// Only the expert level of the network sets groups and spanning tree.
    NetworkNotExpert,
    /// Only the engineer and expert levels of the network set this.
    NetworkNotEngineer,
    BadVlanNumber,
    VlanReserved,
    VlanTaken,
    TooManyVlans,
    UnknownVlan,
    /// Something is still in the VLAN.
    VlanInUse,
    /// A trunk joins switches, or a switch and a router.
    NotATrunk,
    /// Only clients with machines of their own can be kept apart.
    NotKeptApart,
    BadRange,
    NotUnderAttack,
    /// A group takes two to eight cables.
    GroupSize,
    /// A group's cables all join the same two devices, at one speed.
    GroupApart,
    AlreadyGrouped,
    /// Only a switch with spanning tree has it to set.
    NoSpanningTree,
    /// The level would leave a loop that takes the network down.
    WouldLoop,
    /// The level would leave something without a way out.
    LevelCutsOff,
    /// This model or its system cannot be one of a pair.
    CannotPair,
    /// A pair is two routers, or two switches of one model that a cable
    /// joins.
    PairUnfit,
    AlreadyPaired,
    /// The router takes no more internet lines.
    TooManyLines,
    NotModular,
    /// A change of modules already waits for this device.
    RefitWaiting,
    NoOsChoice,
    OsDoesNotRun,
    TooMuchAtOnce,
    UnknownItem,
    OutsideSite,
    OnRoad,
    NotYourLand,
    NotNextToYourLand,
    LandNotForSale,
    LandInUse,
    WouldSplitLand,
    NeedsFloor,
    NeedsRaisedFloor,
    TraysInTheWay,
    HookupInTheWay,
    HookupHere,
    NeedsOuterWall,
    NoRouteToStreet,
    NoExpress,
    UnknownHookup,
    HookupBusy,
    SamePlan,
    OtherProvider,
    BadDesign,
    UnknownDesign,
    TooManyDesigns,
    UnknownOrder,
    NotSold,
    StorageFull,
    ShelvingInTheWay,
    NotInStore,
    NotMounted,
    NoSuchGear,
    SpaceTaken,
    DoesNotFit,
    RackNotEmpty,
    NeedsRack,
    NeedsWall,
    NeedsYard,
    NeedsRoof,
    ClimateIsAutomatic,
    NeedsExpertCooling,
    BadClimate,
    NeedsOutsideWall,
    NeedsTransformer,
    FuelOnTheWay,
    TooLittleFuel,
    NoTankRoom,
    WrongRegion,
    PortTaken,
    NoSuchPort,
    PortsDoNotMatch,
    /// A pipe from the way out of one unit to the way back of another.
    PipesCrossed,
    /// Hoses from a manifold to anything but a coolant unit, or from a rear
    /// door to anything but the loop's own water.
    WrongWaterEnd,
    CannotStandBy,
    /// A rack's water fitting cannot change with pipes on it.
    RackStillPiped,
    NeedsModules,
    ModuleDoesNotFit,
    ModuleMismatch,
    TooFar,
    NoCableLength,
    DifferentRack,
    WrongInlet,
    LowVoltage,
    WrongBreaker,
    NoSlot,
    NoTray,
    TrayGap,
    TrayFull,
    EquipmentThere,
    CablesThere,
    SupplyOrdersFixed,
    UnknownLink,
    NeedsReputation,
    /// The lab has no desk and bench, or fewer benches than a project needs.
    NeedsLab,
    /// Every bench in the lab has a project on it.
    NoFreeBench,
    /// A project needs another to be done first.
    NeedsResearch,
    AlreadyResearched,
    /// There is no such loan on offer, or it is not being repaid.
    UnknownLoan,
    /// The bank lends nothing after a default.
    LoanLocked,
    /// That loan is already being repaid.
    LoanTaken,
    UnknownPool,
    UnknownPlan,
    /// There is no such plan of the site.
    UnknownSitePlan,
    /// There is no such move.
    UnknownMove,
    /// Something chosen is waiting to be moved already.
    AlreadyMoving,
    /// Clients with equipment in what is moved have to be told in time.
    NeedsNotice,
    /// The start of a move is set too far ahead.
    MoveTooFarOff,
    /// The next step of a move waits for cables to be delivered.
    WaitingForParts,
    /// The change is not one that can be planned.
    NotInPlans,
    /// A blueprint that does not hold together.
    BadBlueprint,
    UnknownClient,
    BadPlan,
    NeedsPool,
    WrongPool,
    PoolInUse,
    /// An array names a drive that is not there, one of another kind, or one
    /// that is in an array already.
    BadArrays,
    PlanInUse,
    NotAServer,
    ServerInUse,
    NoRoom,
    CannotAutomate,
    RackRented,
    NotOverdue,
    RiskyDesign,
    ExpertByHand,
    ExpertAutomation,
    ExpertOverload,
    SpaceRented,
    ClientEquipment,
    UnknownOffer,
    UnknownContract,
    MustBid,
    NoBidding,
    BidPending,
    BadBid,
    NeedsSupportedSystem,
    BackupRequired,
    NoBackupPool,
    /// That job is already waiting for the technician.
    UpkeepWaiting,
    NoSuchDrive,
    /// A dead drive is changed as soon as there is a spare.
    DriveDead,
    AlreadyReplacing,
    NoSpareDrive,
    CannotSell,
    NoSuchSpare,
    SellFromPool,
    BadDriveLimit,
    NoAutoDrives,
    /// Only routers and firewalls have rule lists.
    NoRuleList,
    TooManyRules,
    /// The VLAN has no block of addresses.
    NoRange,
    /// The address is not one a machine can have there.
    BadAddress,
    /// A tower case stands on a rack shelf, and the store has none that
    /// holds it.
    NeedsRackShelf,
}

impl CommandError {
    /// Language file key for the message.
    pub fn key(self) -> &'static str {
        match self {
            Self::InvalidName => "error.invalid_name",
            Self::BadColor => "error.bad_color",
            Self::TooManyNotes => "error.too_many_notes",
            Self::UnknownNote => "error.unknown_note",
            Self::AmountNotPositive => "error.amount_not_positive",
            Self::OverLoanLimit => "error.over_loan_limit",
            Self::OverRepayment => "error.over_repayment",
            Self::NotEnoughCash => "error.not_enough_cash",
            Self::NotForTheDesk => "error.not_for_the_desk",
            Self::NothingToDo => "error.nothing_to_do",
            Self::WouldGoOffline => "error.would_go_offline",
            Self::NetworkNotExpert => "error.network_not_expert",
            Self::NetworkNotEngineer => "error.network_not_engineer",
            Self::BadVlanNumber => "error.bad_vlan_number",
            Self::VlanReserved => "error.vlan_reserved",
            Self::VlanTaken => "error.vlan_taken",
            Self::TooManyVlans => "error.too_many_vlans",
            Self::UnknownVlan => "error.unknown_vlan",
            Self::VlanInUse => "error.vlan_in_use",
            Self::NotATrunk => "error.not_a_trunk",
            Self::NotKeptApart => "error.not_kept_apart",
            Self::BadRange => "error.bad_range",
            Self::NotUnderAttack => "error.not_under_attack",
            Self::GroupSize => "error.group_size",
            Self::GroupApart => "error.group_apart",
            Self::AlreadyGrouped => "error.already_grouped",
            Self::NoSpanningTree => "error.no_spanning_tree",
            Self::WouldLoop => "error.would_loop",
            Self::LevelCutsOff => "error.level_cuts_off",
            Self::CannotPair => "error.cannot_pair",
            Self::PairUnfit => "error.pair_unfit",
            Self::AlreadyPaired => "error.already_paired",
            Self::TooManyLines => "error.too_many_lines",
            Self::NotModular => "error.not_modular",
            Self::RefitWaiting => "error.refit_waiting",
            Self::NoOsChoice => "error.no_os_choice",
            Self::OsDoesNotRun => "error.os_does_not_run",
            Self::TooMuchAtOnce => "error.too_much_at_once",
            Self::UnknownItem => "error.unknown_item",
            Self::OutsideSite => "error.outside_site",
            Self::OnRoad => "error.on_road",
            Self::NotYourLand => "error.not_your_land",
            Self::NotNextToYourLand => "error.not_next_to_your_land",
            Self::LandNotForSale => "error.land_not_for_sale",
            Self::LandInUse => "error.land_in_use",
            Self::WouldSplitLand => "error.would_split_land",
            Self::NeedsFloor => "error.needs_floor",
            Self::NeedsRaisedFloor => "error.needs_raised_floor",
            Self::TraysInTheWay => "error.trays_in_the_way",
            Self::HookupInTheWay => "error.hookup_in_the_way",
            Self::HookupHere => "error.hookup_here",
            Self::NeedsOuterWall => "error.needs_outer_wall",
            Self::NoRouteToStreet => "error.no_route_to_street",
            Self::NoExpress => "error.no_express",
            Self::UnknownHookup => "error.unknown_hookup",
            Self::HookupBusy => "error.hookup_busy",
            Self::SamePlan => "error.same_plan",
            Self::OtherProvider => "error.other_provider",
            Self::BadDesign => "error.bad_design",
            Self::UnknownDesign => "error.unknown_design",
            Self::TooManyDesigns => "error.too_many_designs",
            Self::UnknownOrder => "error.unknown_order",
            Self::NotSold => "error.not_sold",
            Self::StorageFull => "error.storage_full",
            Self::ShelvingInTheWay => "error.shelving_in_the_way",
            Self::NotInStore => "error.not_in_store",
            Self::NotMounted => "error.not_mounted",
            Self::NoSuchGear => "error.no_such_gear",
            Self::SpaceTaken => "error.space_taken",
            Self::DoesNotFit => "error.does_not_fit",
            Self::RackNotEmpty => "error.rack_not_empty",
            Self::NeedsRack => "error.needs_rack",
            Self::NeedsWall => "error.needs_wall",
            Self::NeedsYard => "error.needs_yard",
            Self::NeedsRoof => "error.needs_roof",
            Self::ClimateIsAutomatic => "error.climate_is_automatic",
            Self::NeedsExpertCooling => "error.needs_expert_cooling",
            Self::BadClimate => "error.bad_climate",
            Self::NeedsOutsideWall => "error.needs_outside_wall",
            Self::NeedsTransformer => "error.needs_transformer",
            Self::FuelOnTheWay => "error.fuel_on_the_way",
            Self::TooLittleFuel => "error.too_little_fuel",
            Self::NoTankRoom => "error.no_tank_room",
            Self::WrongRegion => "error.wrong_region",
            Self::UnknownPlace => "error.unknown_place",
            Self::UnknownSite => "error.unknown_site",
            Self::TooManySites => "error.too_many_sites",
            Self::PortTaken => "error.port_taken",
            Self::NoSuchPort => "error.no_such_port",
            Self::PortsDoNotMatch => "error.ports_do_not_match",
            Self::PipesCrossed => "error.pipes_crossed",
            Self::WrongWaterEnd => "error.wrong_water_end",
            Self::CannotStandBy => "error.cannot_stand_by",
            Self::RackStillPiped => "error.rack_still_piped",
            Self::NeedsModules => "error.needs_modules",
            Self::ModuleDoesNotFit => "error.module_does_not_fit",
            Self::ModuleMismatch => "error.module_mismatch",
            Self::TooFar => "error.too_far",
            Self::NoCableLength => "error.no_cable_length",
            Self::DifferentRack => "error.different_rack",
            Self::WrongInlet => "error.wrong_inlet",
            Self::LowVoltage => "error.low_voltage",
            Self::WrongBreaker => "error.wrong_breaker",
            Self::NoSlot => "error.no_slot",
            Self::NoTray => "error.no_tray",
            Self::TrayGap => "error.tray_gap",
            Self::TrayFull => "error.tray_full",
            Self::EquipmentThere => "error.equipment_there",
            Self::CablesThere => "error.cables_there",
            Self::SupplyOrdersFixed => "error.supply_orders_fixed",
            Self::UnknownLink => "error.unknown_link",
            Self::NeedsReputation => "error.needs_reputation",
            Self::NeedsLab => "error.needs_lab",
            Self::NoFreeBench => "error.no_free_bench",
            Self::NeedsResearch => "error.needs_research",
            Self::AlreadyResearched => "error.already_researched",
            Self::UnknownLoan => "error.unknown_loan",
            Self::LoanLocked => "error.loan_locked",
            Self::LoanTaken => "error.loan_taken",
            Self::UnknownPool => "error.unknown_pool",
            Self::UnknownPlan => "error.unknown_plan",
            Self::UnknownSitePlan => "error.unknown_site_plan",
            Self::UnknownMove => "error.unknown_move",
            Self::AlreadyMoving => "error.already_moving",
            Self::NeedsNotice => "error.needs_notice",
            Self::MoveTooFarOff => "error.move_too_far_off",
            Self::WaitingForParts => "error.waiting_for_parts",
            Self::NotInPlans => "error.not_in_plans",
            Self::BadBlueprint => "error.bad_blueprint",
            Self::UnknownClient => "error.unknown_client",
            Self::BadPlan => "error.bad_plan",
            Self::NeedsPool => "error.needs_pool",
            Self::WrongPool => "error.wrong_pool",
            Self::PoolInUse => "error.pool_in_use",
            Self::BadArrays => "error.bad_arrays",
            Self::PlanInUse => "error.plan_in_use",
            Self::NotAServer => "error.not_a_server",
            Self::ServerInUse => "error.server_in_use",
            Self::NoRoom => "error.no_room",
            Self::CannotAutomate => "error.cannot_automate",
            Self::RackRented => "error.rack_rented",
            Self::NotOverdue => "error.not_overdue",
            Self::RiskyDesign => "error.risky_design",
            Self::ExpertByHand => "error.expert_by_hand",
            Self::ExpertAutomation => "error.expert_automation",
            Self::ExpertOverload => "error.expert_overload",
            Self::SpaceRented => "error.space_rented",
            Self::ClientEquipment => "error.client_equipment",
            Self::UnknownOffer => "error.unknown_offer",
            Self::UnknownContract => "error.unknown_contract",
            Self::MustBid => "error.must_bid",
            Self::NoBidding => "error.no_bidding",
            Self::BidPending => "error.bid_pending",
            Self::BadBid => "error.bad_bid",
            Self::NeedsSupportedSystem => "error.needs_supported_system",
            Self::BackupRequired => "error.backup_required",
            Self::NoBackupPool => "error.no_backup_pool",
            Self::NoSuchDrive => "error.no_such_drive",
            Self::DriveDead => "error.drive_dead",
            Self::AlreadyReplacing => "error.already_replacing",
            Self::NoSpareDrive => "error.no_spare_drive",
            Self::CannotSell => "error.cannot_sell",
            Self::NoSuchSpare => "error.no_such_spare",
            Self::SellFromPool => "error.sell_from_pool",
            Self::BadDriveLimit => "error.bad_drive_limit",
            Self::NoAutoDrives => "error.no_auto_drives",
            Self::NoRuleList => "error.no_rule_list",
            Self::TooManyRules => "error.too_many_rules",
            Self::NoRange => "error.no_range",
            Self::BadAddress => "error.bad_address",
            Self::UpkeepWaiting => "error.upkeep_waiting",
            Self::NeedsRackShelf => "error.needs_rack_shelf",
        }
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl std::error::Error for CommandError {}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= MAX_NAME_CHARS
        && !name.chars().any(char::is_control)
}

fn require(ok: bool, error: CommandError) -> Result<(), CommandError> {
    if ok { Ok(()) } else { Err(error) }
}

/// What a command would do to the company's money.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quote {
    /// Negative for a refund.
    pub cost: Money,
    /// Why the command would be refused, if it would be.
    pub error: Option<CommandError>,
}

/// A change that has been checked but not paid for.
struct Work {
    change: Change,
    cost: Money,
}

enum Change {
    Campus(Box<Campus>),
    Shop(Box<Shop>),
    Plant(Box<(Plant, Shop, Business)>),
    /// A change that reaches many parts of the game.
    Whole(Box<GameState>),
}

impl GameState {
    /// Applies a command, or leaves the state untouched and says why not.
    /// Commands do not advance time, so they work while the game is paused.
    pub fn apply(&mut self, registry: &Registry, command: &Command) -> Result<(), CommandError> {
        use CommandError as E;
        let company = &mut self.company;
        match command {
            Command::Style(change) => {
                let (campus, plant) = (&self.campus, &self.plant);
                self.style.apply(registry, campus, plant, change)?;
            }
            Command::RenameCompany { name } => {
                require(valid_name(name), E::InvalidName)?;
                company.name.clone_from(name);
            }
            Command::BuySite { place, name } => self.buy_site(registry, place, name)?,
            &Command::SwitchSite { site } => self.switch_site(site)?,
            &Command::LinkSites { a, b } => self.link_sites(registry, a, b)?,
            &Command::UnlinkSites { a, b } => self.unlink_sites(a, b)?,
            &Command::TransferStaff { employee, to } => {
                self.transfer_staff(registry, employee, to)?
            }
            Command::ShipSpares {
                part,
                length_m,
                count,
                to,
            } => {
                let stock = crate::plant::Stock {
                    part: part.clone(),
                    length_m: *length_m,
                };
                self.ship_spares(registry, &stock, *count, *to)?
            }
            Command::SetInsurance { policy } => self.set_policy(registry, policy.as_ref())?,
            Command::BuildSafeguard { safeguard } => self.build_safeguard(registry, safeguard)?,
            Command::RemoveSafeguard { safeguard } => self.remove_safeguard(safeguard)?,
            &Command::TakeLoan { amount } => {
                require(amount > Money::ZERO, E::AmountNotPositive)?;
                require(
                    amount <= company.loan_limit.minus(company.loan),
                    E::OverLoanLimit,
                )?;
                company.loan = company.loan.plus(amount);
                company.cash = company.cash.plus(amount);
            }
            &Command::RepayLoan { amount } => {
                require(amount > Money::ZERO, E::AmountNotPositive)?;
                require(amount <= company.loan, E::OverRepayment)?;
                require(company.can_pay(amount), E::NotEnoughCash)?;
                company.loan = company.loan.minus(amount);
                company.cash = company.cash.minus(amount);
            }
            _ => {
                self.carry(registry, command)?;
                self.after(registry, command);
            }
        }
        Ok(())
    }

    /// Applies a command that changes more than the company's money, without
    /// what the technician level would then do by itself.
    pub(crate) fn carry(
        &mut self,
        registry: &Registry,
        command: &Command,
    ) -> Result<(), CommandError> {
        let work = self.prepare(registry, command)?;
        require(self.can_afford(work.cost), CommandError::NotEnoughCash)?;
        match work.change {
            Change::Campus(campus) => self.campus = *campus,
            Change::Shop(shop) => self.shop = *shop,
            Change::Plant(all) => (self.plant, self.shop, self.business) = *all,
            Change::Whole(state) => *self = *state,
        }
        self.company.cash = self.company.cash.minus(work.cost);
        Ok(())
    }

    /// What the technician level does for the player once a command is done.
    fn after(&mut self, registry: &Registry, command: &Command) {
        if self.level_of(Skill::Cooling) == Complexity::Technician
            && matches!(
                command,
                Command::Install { .. }
                    | Command::Move { .. }
                    | Command::SetComplexity { .. }
                    | Command::SetLevel { .. }
                    | Command::LayTrays { .. }
            )
        {
            self.auto_lines(registry);
            self.auto_pipes(registry);
            self.auto_ducts(registry);
        }
        if self.level_of(Skill::Cabling) != Complexity::Technician {
            return;
        }
        match command {
            Command::Install { items } => {
                self.plant.want_cables(items.iter().map(|p| p.gear));
            }
            Command::Move { gear, .. } => self.plant.want_cables([*gear]),
            Command::SetComplexity { .. }
            | Command::SetLevel { .. }
            | Command::MoveHookup { .. } => {
                self.plant.want_cables_for_all();
            }
            _ => return,
        }
        self.auto_cable(registry);
    }

    /// Runs what cables can be run for equipment still waiting for them, as
    /// far as there is money for them.
    pub(crate) fn auto_cable(&mut self, registry: &Registry) {
        self.auto_chain(registry);
        let wanting = self.plant.wanting_cables(registry);
        for &gear in &wanting {
            self.plant.drop_satisfied(registry, gear);
            for spec in self
                .plant
                .plan_gear(registry, &self.campus, gear, self.date())
            {
                self.run_if_paid(registry, spec);
            }
        }
        // Management controllers come after everything has its other cables,
        // so that they never take a port that a server needs.
        for gear in wanting {
            if let Some(spec) = self.plant.plan_management(registry, &self.campus, gear) {
                self.run_if_paid(registry, spec);
            }
            self.plant.drop_satisfied(registry, gear);
        }
    }

    /// Runs a cable, if it can be run and paid for.
    fn run_if_paid(&mut self, registry: &Registry, spec: LinkSpec) {
        let (mut plant, mut shop) = (self.plant.clone(), self.shop.clone());
        let when = (self.date(), self.tick());
        let run = plant.connect(registry, &self.campus, &mut shop, when, &[spec]);
        if let Ok(cost) = run
            && self.company.can_pay(cost)
        {
            (self.plant, self.shop) = (plant, shop);
            self.company.cash = self.company.cash.minus(cost);
        }
    }

    /// Runs the lines of indoor units, as the technician level of cooling
    /// does.
    pub(crate) fn auto_lines(&mut self, registry: &Registry) {
        for unit in self.plant.wanting_lines(registry) {
            for spec in self.plant.plan_lines(registry, unit) {
                let (mut plant, mut shop) = (self.plant.clone(), self.shop.clone());
                let when = (self.date(), self.tick());
                let run = plant.connect(registry, &self.campus, &mut shop, when, &[spec]);
                if let Ok(cost) = run
                    && self.company.can_pay(cost)
                {
                    (self.plant, self.shop) = (plant, shop);
                    self.company.cash = self.company.cash.minus(cost);
                    break;
                }
            }
        }
    }

    /// Joins what is on a chilled water loop with pipes, as the technician
    /// level of cooling does: both pipes of a pair at once.
    pub(crate) fn auto_pipes(&mut self, registry: &Registry) {
        // Each pair joined may make way for another.
        for _ in 0..64 {
            let mut joined = false;
            for specs in self.plant.plan_loop(registry, &self.campus) {
                let (mut plant, mut shop) = (self.plant.clone(), self.shop.clone());
                let when = (self.date(), self.tick());
                let run = plant.connect(registry, &self.campus, &mut shop, when, &specs);
                if let Ok(cost) = run
                    && self.company.can_pay(cost)
                {
                    (self.plant, self.shop) = (plant, shop);
                    self.company.cash = self.company.cash.minus(cost);
                    joined = true;
                    break;
                }
            }
            if !joined {
                return;
            }
        }
    }

    /// Runs ducts to the vents that have none, as the technician level of
    /// cooling does, as far as there is money for them.
    pub(crate) fn auto_ducts(&mut self, registry: &Registry) {
        // Each duct run may be what the next one joins.
        for _ in 0..64 {
            let mut run = false;
            for (kind, tiles) in self.plant.plan_ducts(registry, &self.campus) {
                let mut campus = self.campus.clone();
                if let Ok(cost) = campus.lay_trays(registry, &tiles, &kind)
                    && self.company.can_pay(cost)
                {
                    self.campus = campus;
                    self.company.cash = self.company.cash.minus(cost);
                    self.business.record_upkeep(cost);
                    run = true;
                    break;
                }
            }
            if !run {
                return;
            }
        }
    }

    /// Joins the power chain up as the technician level would.
    fn auto_chain(&mut self, registry: &Registry) {
        let (out, run) = self.plant.plan_chain(registry);
        if out.is_empty() && run.is_empty() {
            return;
        }
        let (mut plant, mut shop) = (self.plant.clone(), self.shop.clone());
        if !out.is_empty() && plant.disconnect(&out).is_err() {
            return;
        }
        let mut cost = Money::ZERO;
        for spec in run {
            let when = (self.date(), self.tick());
            let mut trial = (plant.clone(), shop.clone());
            if let Ok(more) = trial
                .0
                .connect(registry, &self.campus, &mut trial.1, when, &[spec])
            {
                (plant, shop) = trial;
                cost = cost.plus(more);
            }
        }
        if self.company.can_pay(cost) {
            (self.plant, self.shop) = (plant, shop);
            self.company.cash = self.company.cash.minus(cost);
        }
    }

    /// Whether the levels can be changed, and if so changes them.
    fn set_levels(&mut self, registry: &Registry, to: Levels) -> Result<(), CommandError> {
        use CommandError as E;
        let from = self.levels();
        require(from != to, E::NothingToDo)?;
        // What is built and bought must not stop working over it.
        if to.chores == Complexity::Expert && from.chores != Complexity::Expert {
            require(!self.business.has_automation(), E::ExpertAutomation)?;
        }
        if to.power == Complexity::Expert && from.power != Complexity::Expert {
            let flow = self.power_flow(registry);
            require(!self.plant.over_long_limit(&flow), E::ExpertOverload)?;
        }
        if to.network != from.network {
            // A higher level can find a loop in cables that did no harm.
            let before = self.network(registry);
            self.plant.net_level = to.network;
            // Clients who were kept apart for you are now yours to keep apart.
            if from.network == Complexity::Technician {
                let (business, ground) = self.ground(registry);
                business.separate_clients(registry, ground.plant);
            }
            let after = self.network(registry);
            let new_loop = after.looped.iter().any(|g| !before.looped.contains(g));
            require(!new_loop, E::WouldLoop)?;
            let cut = before.online.keys().any(|g| !after.online.contains_key(g));
            require(!cut, E::LevelCutsOff)?;
        }
        let (business, mut ground) = self.ground(registry);
        business.change_levels(&mut ground, to);
        self.plant.leave_levels(from, to);
        self.plant.feeders_on_trays = to.power == Complexity::Expert;
        self.plant.lines_on_trays = to.cooling != Complexity::Technician;
        Ok(())
    }

    /// What [`GameState::apply`] would charge, without doing anything. The cost
    /// is zero if the command cannot be carried out at any price.
    pub fn quote(&self, registry: &Registry, command: &Command) -> Quote {
        if let Command::BuySite { place, name } = command {
            return match self.check_buy_site(registry, place, name) {
                Ok(cost) => Quote {
                    cost,
                    error: (!self.can_afford(cost)).then_some(CommandError::NotEnoughCash),
                },
                Err(error) => Quote {
                    cost: Money::ZERO,
                    error: Some(error),
                },
            };
        }
        match *command {
            Command::TransferStaff { to, .. } => {
                return self.quote_trip(
                    self.move_price(registry, to).map(|(c, _)| c),
                    command,
                    registry,
                );
            }
            Command::ShipSpares { to, count, .. } => {
                return self.quote_trip(
                    self.ship_price(registry, to)
                        .map(|(c, _)| Money::from_cents(c.cents() * i64::from(count))),
                    command,
                    registry,
                );
            }
            _ => {}
        }
        if let &Command::LinkSites { a, b } = command {
            return match self.link_price(registry, a, b) {
                Ok((cost, _)) => Quote {
                    cost,
                    error: (!self.can_afford(cost)).then_some(CommandError::NotEnoughCash),
                },
                Err(error) => Quote {
                    cost: Money::ZERO,
                    error: Some(error),
                },
            };
        }
        if let Command::BuildSafeguard { safeguard } = command {
            return match self.check_safeguard(registry, safeguard) {
                Ok(cost) => Quote {
                    cost,
                    error: (!self.can_afford(cost)).then_some(CommandError::NotEnoughCash),
                },
                Err(error) => Quote {
                    cost: Money::ZERO,
                    error: Some(error),
                },
            };
        }
        let money_only = matches!(
            command,
            Command::Style(_)
                | Command::SwitchSite { .. }
                | Command::SetInsurance { .. }
                | Command::UnlinkSites { .. }
                | Command::RemoveSafeguard { .. }
                | Command::RenameCompany { .. }
                | Command::TakeLoan { .. }
                | Command::RepayLoan { .. }
        );
        if money_only {
            return Quote {
                cost: Money::ZERO,
                error: self.clone().apply(registry, command).err(),
            };
        }
        match self.prepare(registry, command) {
            Ok(work) => Quote {
                cost: work.cost,
                error: (!self.can_afford(work.cost)).then_some(CommandError::NotEnoughCash),
            },
            Err(error) => Quote {
                cost: Money::ZERO,
                error: Some(error),
            },
        }
    }

    /// A quote for a command that moves things between sites: the price is
    /// known, and what else might refuse it is found by trying it.
    fn quote_trip(
        &self,
        price: Result<Money, CommandError>,
        command: &Command,
        registry: &Registry,
    ) -> Quote {
        match price {
            Ok(cost) => Quote {
                cost,
                error: self.clone().apply(registry, command).err(),
            },
            Err(error) => Quote {
                cost: Money::ZERO,
                error: Some(error),
            },
        }
    }

    /// Refunds are always possible, even in debt.
    pub(crate) fn can_afford(&self, cost: Money) -> bool {
        self.company.can_pay(cost)
    }

    /// Commands about plans of the site. Only carrying one out costs anything.
    fn prepare_planning(
        &self,
        registry: &Registry,
        command: &Command,
    ) -> Result<Option<Work>, CommandError> {
        let mut state;
        let mut cost = Money::ZERO;
        match command {
            Command::NewSitePlan { name } => {
                state = self.clone();
                state.new_plan(name)?;
            }
            Command::RenameSitePlan { plan, name } => {
                state = self.clone();
                state.rename_plan(*plan, name)?;
            }
            &Command::DeleteSitePlan { plan } => {
                state = self.clone();
                state.delete_plan(plan)?;
            }
            Command::PlanEdit { plan, edit } => {
                state = self.clone();
                state.edit_plan(registry, *plan, edit)?;
            }
            Command::Unplan { plan, items } => {
                state = self.clone();
                state.unplan(registry, *plan, items)?;
            }
            Command::CarryOut {
                plan,
                items,
                together,
            } => {
                state = self.carry_out(registry, *plan, items, *together)?;
                // What the copy spent is what is charged.
                cost = self.company.cash.minus(state.company.cash);
                state.company.cash = self.company.cash;
            }
            Command::PlaceBlueprint {
                placement,
                plan,
                carry,
            } => {
                state = self.place_blueprint(registry, placement, *plan, *carry)?.0;
                cost = self.company.cash.minus(state.company.cash);
                state.company.cash = self.company.cash;
            }
            Command::MoveArea { request } => {
                state = self.confirm_move(registry, request)?;
                cost = self.company.cash.minus(state.company.cash);
                state.company.cash = self.company.cash;
            }
            &Command::CancelMove { number } => {
                state = self.clone();
                state.cancel_move(number)?;
            }
            &Command::HoldPlan { plan } => {
                state = self.clone();
                state.hold_plan(plan)?;
            }
            _ => return Ok(None),
        }
        Ok(Some(Work {
            change: Change::Whole(Box::new(state)),
            cost,
        }))
    }

    /// Works on a copy of the part of the state that a command changes, so
    /// that a refused command leaves no trace.
    fn prepare(&self, registry: &Registry, command: &Command) -> Result<Work, CommandError> {
        if let Command::Script { module, action } = command {
            let mut state = self.clone();
            state.run_script(registry, module, action)?;
            return Ok(Work {
                change: Change::Whole(Box::new(state)),
                cost: Money::ZERO,
            });
        }
        if let Some(work) = self.prepare_planning(registry, command)? {
            return Ok(work);
        }
        let levels = match *command {
            Command::SetComplexity { complexity } => Some(Levels::all(complexity)),
            Command::SetLevel { skill, level } => Some(self.levels().with(skill, level)),
            _ => None,
        };
        if let Some(levels) = levels {
            let mut state = self.clone();
            state.set_levels(registry, levels)?;
            return Ok(Work {
                change: Change::Whole(Box::new(state)),
                cost: Money::ZERO,
            });
        }
        if let Command::AdoptNetworkRules = command {
            return Ok(Work {
                change: Change::Whole(Box::new(self.adopt_network_rules(registry)?)),
                cost: Money::ZERO,
            });
        }
        if let Some(work) = self.prepare_move_hookup(registry, command)? {
            return Ok(work);
        }
        if let Some(work) = self.prepare_business(registry, command)? {
            return Ok(work);
        }
        if let Command::Sell { items } = command {
            return self.prepare_sale(registry, items);
        }
        if let Some(work) = self.prepare_shop(registry, command)? {
            return Ok(work);
        }
        if let Some(work) = self.prepare_plant(registry, command)? {
            return Ok(work);
        }
        let mut campus = self.campus.clone();
        let now = self.tick();
        let cost = match command {
            Command::Style(_)
            | Command::RenameCompany { .. }
            | Command::BuySite { .. }
            | Command::SwitchSite { .. }
            | Command::SetInsurance { .. }
            | Command::TransferStaff { .. }
            | Command::ShipSpares { .. }
            | Command::LinkSites { .. }
            | Command::UnlinkSites { .. }
            | Command::BuildSafeguard { .. }
            | Command::RemoveSafeguard { .. }
            | Command::TakeLoan { .. }
            | Command::RepayLoan { .. } => unreachable!("handled by the caller"),
            Command::Script { .. } => unreachable!("handled above"),
            &Command::BuyLand { area } => campus.buy_land(area)?,
            &Command::SellLand { area } => campus.sell_land(area)?,
            Command::LayFloor { area, kind } => campus.lay_floor(registry, *area, kind)?,
            &Command::RemoveFloor { area } => campus.remove_floor(area)?,
            Command::BuildWalls { edges, kind } => campus.build_walls(registry, edges, kind)?,
            Command::RemoveWalls { edges } => campus.remove_walls(edges)?,
            Command::LayTrays { tiles, kind } => campus.lay_trays(registry, tiles, kind)?,
            Command::RemoveTrays {
                tiles,
                mount,
                carries,
            } => campus.remove_trays(tiles, *mount, *carries)?,
            Command::OrderHookup {
                plan,
                edge,
                express,
            } => campus.order_hookup(registry, now, plan, *edge, *express)?,
            Command::ChangeHookup {
                hookup,
                plan,
                express,
            } => campus.change_hookup(registry, now, *hookup, plan, *express)?,
            &Command::CancelHookupChange { hookup } => campus.cancel_change(hookup)?,
            &Command::RemoveHookup { hookup } => campus.remove_hookup(hookup)?,
            Command::MoveHookup { .. }
            | Command::NewSitePlan { .. }
            | Command::RenameSitePlan { .. }
            | Command::DeleteSitePlan { .. }
            | Command::PlanEdit { .. }
            | Command::Unplan { .. }
            | Command::CarryOut { .. }
            | Command::PlaceBlueprint { .. }
            | Command::MoveArea { .. }
            | Command::CancelMove { .. }
            | Command::HoldPlan { .. } => unreachable!("handled above"),
            Command::LayShelving {
                tiles,
                kind,
                along_y,
            } => campus.lay_shelving(registry, tiles, kind, *along_y)?,
            Command::RemoveShelving { tiles } => campus.remove_shelving(tiles)?,
            Command::SaveDesign { .. }
            | Command::DeleteDesign { .. }
            | Command::OrderServers { .. }
            | Command::CancelOrder { .. }
            | Command::OrderParts { .. }
            | Command::SaveNetDesign { .. }
            | Command::DeleteNetDesign { .. }
            | Command::OrderChassis { .. } => unreachable!("handled by the shop"),
            Command::Install { .. }
            | Command::Remove { .. }
            | Command::Connect { .. }
            | Command::Disconnect { .. }
            | Command::ResetBreaker { .. }
            | Command::SwitchBreaker { .. }
            | Command::ResetMain { .. }
            | Command::SetLoadTest { .. }
            | Command::RenameRack { .. }
            | Command::Move { .. }
            | Command::OrderFuel { .. }
            | Command::SetFuelTopUp { .. }
            | Command::OrderUpkeep { .. }
            | Command::SetUpkeep { .. }
            | Command::SetChecks { .. }
            | Command::SetRunMode { .. }
            | Command::SetRotation { .. }
            | Command::SetServiceContract { .. }
            | Command::ReplaceCable { .. }
            | Command::TestCable { .. }
            | Command::MoveCircuit { .. }
            | Command::ReplaceCables { .. }
            | Command::SetBlanking { .. }
            | Command::SetRackWater { .. }
            | Command::SetRoomClimate { .. }
            | Command::RefitChassis { .. }
            | Command::CancelRefit { .. }
            | Command::SetNetOs { .. }
            | Command::GroupCables { .. }
            | Command::UngroupCables { .. }
            | Command::SetSpanningTree { .. }
            | Command::SetRootSwitch { .. }
            | Command::PairDevices { .. }
            | Command::CreateVlan { .. }
            | Command::RenameVlan { .. }
            | Command::DeleteVlan { .. }
            | Command::SetPortVlan { .. }
            | Command::SetTrunk { .. }
            | Command::SetVlanRange { .. }
            | Command::SetRules { .. }
            | Command::SetDhcpPool { .. }
            | Command::SetStaticAddress { .. }
            | Command::UnpairDevice { .. }
            | Command::Recable { .. } => unreachable!("handled by the plant"),
            Command::CreatePool { .. }
            | Command::RenamePool { .. }
            | Command::DeletePool { .. }
            | Command::SetOversell { .. }
            | Command::SetPoolStorage { .. }
            | Command::SetServerArrays { .. }
            | Command::ReplaceDrive { .. }
            | Command::DiscardDrive { .. }
            | Command::SetDriveCare { .. }
            | Command::AssignServer { .. }
            | Command::SavePlan { .. }
            | Command::DeletePlan { .. }
            | Command::AnswerRequest { .. }
            | Command::DropClient { .. }
            | Command::SetTicketPriority { .. }
            | Command::SetAutomation { .. }
            | Command::SetColoRack { .. }
            | Command::AnswerTicket { .. }
            | Command::SetDeskByHand { .. }
            | Command::AcceptOffer { .. }
            | Command::BidOffer { .. }
            | Command::DeclineOffer { .. }
            | Command::CancelContract { .. }
            | Command::Hire { .. }
            | Command::StartResearch { .. }
            | Command::StopResearch { .. }
            | Command::WinBack { .. }
            | Command::TakeBankLoan { .. }
            | Command::SetLobby { .. }
            | Command::SetAdBudget { .. }
            | Command::RepayBankLoan { .. }
            | Command::Dismiss { .. }
            | Command::SetShift { .. }
            | Command::SetSpareFloor { .. }
            | Command::SetRush { .. }
            | Command::PinTickets { .. }
            | Command::SaveMaintenancePlan { .. }
            | Command::DeleteMaintenancePlan { .. }
            | Command::ImportUpkeepSchedules
            | Command::SetOnCall { .. }
            | Command::SendOnCourse { .. }
            | Command::HireCandidate { .. }
            | Command::SuspendClient { .. }
            | Command::SetAutoSuspend { .. }
            | Command::SetBackupHour { .. }
            | Command::SetApproval { .. }
            | Command::SetClientVlan { .. }
            | Command::SetFiltered { .. }
            | Command::SetNullRoute { .. }
            | Command::PatchDevice { .. } => unreachable!("handled by the business"),
            Command::Sell { .. } => unreachable!("handled above"),
            Command::SetComplexity { .. }
            | Command::SetLevel { .. }
            | Command::AdoptNetworkRules => unreachable!("handled above"),
        };
        // Nothing may be built over, or taken from under, what is installed.
        self.plant.check_campus(&campus)?;
        Ok(Work {
            change: Change::Campus(Box::new(campus)),
            cost,
        })
    }

    /// The game after a connection has moved, what that costs, and what it
    /// does to the cables on it.
    fn hookup_moved(
        &self,
        registry: &Registry,
        hookup: u32,
        edge: Edge,
    ) -> Result<(GameState, Money, MoveReport), CommandError> {
        let mut state = self.clone();
        let now = state.tick();
        let cost = state.campus.move_hookup(registry, now, hookup, edge)?;
        let when = (state.date(), now);
        let (cables, report) =
            state
                .plant
                .follow_hookup(registry, &state.campus, &mut state.shop, when, hookup)?;
        state.plant.check_campus(&state.campus)?;
        state.business.check_tickets(&state.plant);
        Ok((state, cost.plus(cables), report))
    }

    /// What moving a connection would do to its cables, if it can be done at
    /// all.
    pub fn hookup_move_report(
        &self,
        registry: &Registry,
        hookup: u32,
        edge: Edge,
    ) -> Option<MoveReport> {
        self.hookup_moved(registry, hookup, edge)
            .ok()
            .map(|(.., report)| report)
    }

    /// [`GameState::prepare`] for moving a connection, which takes the cables
    /// on it along.
    fn prepare_move_hookup(
        &self,
        registry: &Registry,
        command: &Command,
    ) -> Result<Option<Work>, CommandError> {
        let &Command::MoveHookup { hookup, edge } = command else {
            return Ok(None);
        };
        let (state, cost, _) = self.hookup_moved(registry, hookup, edge)?;
        Ok(Some(Work {
            change: Change::Whole(Box::new(state)),
            cost,
        }))
    }

    /// [`GameState::prepare`] for commands about selling. Returns nothing for
    /// others.
    fn prepare_business(
        &self,
        registry: &Registry,
        command: &Command,
    ) -> Result<Option<Work>, CommandError> {
        let selling = matches!(
            command,
            Command::CreatePool { .. }
                | Command::RenamePool { .. }
                | Command::DeletePool { .. }
                | Command::SetOversell { .. }
                | Command::SetPoolStorage { .. }
                | Command::SetServerArrays { .. }
                | Command::ReplaceDrive { .. }
                | Command::DiscardDrive { .. }
                | Command::SetDriveCare { .. }
                | Command::AssignServer { .. }
                | Command::SavePlan { .. }
                | Command::DeletePlan { .. }
                | Command::AnswerRequest { .. }
                | Command::DropClient { .. }
                | Command::SetTicketPriority { .. }
                | Command::SetAutomation { .. }
                | Command::SetBackupHour { .. }
                | Command::SetApproval { .. }
                | Command::SetClientVlan { .. }
                | Command::SetFiltered { .. }
                | Command::SetNullRoute { .. }
                | Command::PatchDevice { .. }
                | Command::SetColoRack { .. }
                | Command::AnswerTicket { .. }
                | Command::SetDeskByHand { .. }
                | Command::AcceptOffer { .. }
                | Command::BidOffer { .. }
                | Command::DeclineOffer { .. }
                | Command::CancelContract { .. }
                | Command::Hire { .. }
                | Command::StartResearch { .. }
                | Command::StopResearch { .. }
                | Command::WinBack { .. }
                | Command::TakeBankLoan { .. }
                | Command::SetLobby { .. }
                | Command::SetAdBudget { .. }
                | Command::RepayBankLoan { .. }
                | Command::Dismiss { .. }
                | Command::SetShift { .. }
                | Command::SetSpareFloor { .. }
                | Command::SetRush { .. }
                | Command::PinTickets { .. }
                | Command::SaveMaintenancePlan { .. }
                | Command::DeleteMaintenancePlan { .. }
                | Command::ImportUpkeepSchedules
                | Command::SetOnCall { .. }
                | Command::SendOnCourse { .. }
                | Command::HireCandidate { .. }
                | Command::SuspendClient { .. }
                | Command::SetAutoSuspend { .. }
        );
        if !selling {
            return Ok(None);
        }
        let mut state = self.clone();
        let mut cost = Money::ZERO;
        let (business, mut ground) = state.ground(registry);
        match command {
            Command::CreatePool { name, system } => {
                business.create_pool(registry, name, system)?;
            }
            Command::RenamePool { pool, name } => business.rename_pool(*pool, name)?,
            &Command::DeletePool { pool } => business.delete_pool(pool)?,
            &Command::SetOversell { pool, oversell } => business.set_oversell(pool, oversell)?,
            &Command::AssignServer { gear, pool } => {
                business.assign(registry, ground.plant, gear, pool)?;
            }
            Command::SavePlan {
                number,
                terms,
                keep_old_prices,
            } => business.save_plan(registry, *number, terms, *keep_old_prices)?,
            &Command::DeletePlan { plan } => business.delete_plan(plan)?,
            &Command::AnswerRequest { client, accept } => {
                business.answer_request(&mut ground, client, accept)?;
            }
            &Command::DropClient { client } => business.drop_client(&mut ground, client)?,
            Command::SetTicketPriority { kind, priority } => {
                business.set_priority(registry, kind, *priority)?;
            }
            Command::SetAutomation { kind, on } => {
                cost = business.set_automation(registry, ground.plant, kind, *on)?;
            }
            &Command::SetPoolStorage {
                pool,
                raid,
                hot_spare,
            } => {
                business.set_pool_storage(registry, ground.plant, pool, raid, hot_spare)?;
            }
            Command::SetServerArrays { gear, arrays } => {
                business.set_server_arrays(registry, ground.plant, *gear, arrays)?;
            }
            &Command::ReplaceDrive { gear, slot } => {
                business.replace_drive(&mut ground, gear, slot)?;
            }
            Command::DiscardDrive { part, index } => {
                Business::discard_drive(ground.plant, part, *index)?;
            }
            &Command::SetDriveCare { care } => business.set_drive_care(care)?,
            &Command::SetColoRack { rack, on } => {
                business.set_colo_rack(ground.plant, rack, on)?;
            }
            &Command::AnswerTicket { ticket, choice } => {
                business.answer_ticket(&mut ground, ticket, choice)?;
            }
            &Command::SetDeskByHand { on } => business.set_desk_by_hand(on)?,
            &Command::AcceptOffer {
                offer,
                pool,
                backup,
            } => business.accept_offer(&mut ground, offer, pool, backup)?,
            &Command::BidOffer {
                offer,
                percent,
                pool,
                backup,
            } => business.bid(&mut ground, offer, percent, pool, backup)?,
            &Command::DeclineOffer { offer } => business.decline_offer(offer)?,
            &Command::CancelContract { contract } => {
                // The fee for walking away comes out as it is charged, so
                // debt does not hold anyone to a contract.
                business.cancel_contract(&mut ground, contract)?;
            }
            Command::Hire { role } => cost = business.hire(&mut ground, role)?,
            Command::StartResearch { project } => {
                cost = business.start_research(&mut ground, project)?;
            }
            Command::StopResearch { project } => business.stop_research(project)?,
            Command::SetAdBudget { segment, daily } => {
                business.set_ad_budget(registry, segment, *daily)?;
            }
            &Command::SetLobby { tile } => {
                business.mark_lobby(registry, ground.campus, tile)?;
            }
            Command::TakeBankLoan { offer } => business.take_bank_loan(&mut ground, offer)?,
            Command::RepayBankLoan { offer } => business.repay_bank_loan(&mut ground, offer)?,
            &Command::WinBack { number, discount } => {
                business.win_back(&mut ground, number, discount)?;
            }
            &Command::Dismiss { number } => business.dismiss(&mut ground, number)?,
            Command::SetSpareFloor { part, least } => {
                business.set_spare_floor(registry, part, *least)?;
            }
            &Command::SetRush { rush } => business.set_rush(&mut ground, rush)?,
            Command::PinTickets { kind, to } => business.set_pin(registry, kind, *to)?,
            &Command::SaveMaintenancePlan { number, rule } => {
                business.save_maintenance_plan(number, rule)?;
            }
            &Command::DeleteMaintenancePlan { number } => {
                business.delete_maintenance_plan(number)?;
            }
            Command::ImportUpkeepSchedules => {
                business.import_schedules(registry, ground.plant, ground.campus)?;
            }
            &Command::SetShift { number, shift } => business.set_shift(number, shift)?,
            &Command::SetOnCall { number, on_call } => business.set_on_call(number, on_call)?,
            &Command::SendOnCourse { number, trade } => {
                cost = business.send_on_course(&mut ground, number, trade)?;
            }
            &Command::HireCandidate { week, slot } => {
                cost = business.hire_candidate(&mut ground, week, slot)?;
            }
            &Command::SuspendClient { client, suspend } => {
                business.suspend_client(&mut ground, client, suspend)?;
            }
            &Command::SetAutoSuspend { months } => cost = business.set_auto_suspend(months)?,
            &Command::SetBackupHour { hour } => business.set_backup_hour(hour)?,
            &Command::SetApproval { approval } => business.set_approval(&mut ground, approval)?,
            &Command::SetClientVlan { client, vlan } => {
                business.set_client_vlan(ground.plant, client, vlan)?;
            }
            &Command::SetFiltered { client, on } => business.set_filtered(client, on)?,
            &Command::SetNullRoute { client, on } => business.set_null_route(client, on)?,
            &Command::PatchDevice { gear } => business.patch_device(&mut ground, gear)?,
            _ => unreachable!("matched above"),
        }
        Ok(Some(Work {
            change: Change::Whole(Box::new(state)),
            cost,
        }))
    }

    /// [`GameState::prepare`] for server commands. Returns nothing for others.
    fn prepare_shop(
        &self,
        registry: &Registry,
        command: &Command,
    ) -> Result<Option<Work>, CommandError> {
        let mut shop = match command {
            Command::SaveDesign { .. }
            | Command::DeleteDesign { .. }
            | Command::OrderServers { .. }
            | Command::CancelOrder { .. }
            | Command::OrderParts { .. }
            | Command::SaveNetDesign { .. }
            | Command::DeleteNetDesign { .. }
            | Command::OrderChassis { .. } => self.shop.clone(),
            _ => return Ok(None),
        };
        let cost = match command {
            Command::SaveDesign {
                number,
                name,
                design,
            } => {
                shop.save(*number, name, design)?;
                Money::ZERO
            }
            &Command::DeleteDesign { number } => {
                shop.delete(number)?;
                Money::ZERO
            }
            Command::OrderServers {
                name,
                design,
                count,
            } => {
                let when = (self.date(), self.tick());
                let reputation = self.business.trust(registry);
                let strict = self.level_of(Skill::Hardware) == Complexity::Expert;
                require(
                    !strict || server::risks(registry, design).next().is_none(),
                    CommandError::RiskyDesign,
                )?;
                let cost = shop.order(registry, when, name, design, *count, reputation)?;
                self.check_room(registry, &shop)?;
                cost
            }
            Command::OrderParts {
                part,
                length_m,
                count,
            } => {
                self.check_region(registry, part)?;
                let when = (self.date(), self.tick());
                let reputation = self.business.trust(registry);
                let cost = shop.order_parts(registry, when, part, *length_m, *count, reputation)?;
                self.check_room(registry, &shop)?;
                cost
            }
            &Command::CancelOrder { number } => Money::ZERO.minus(shop.cancel(number)?),
            Command::SaveNetDesign {
                number,
                name,
                design,
            } => {
                shop.save_net(*number, name, design)?;
                Money::ZERO
            }
            &Command::DeleteNetDesign { number } => {
                shop.delete_net(number)?;
                Money::ZERO
            }
            Command::OrderChassis { design, count } => {
                let when = (self.date(), self.tick());
                let reputation = self.business.trust(registry);
                let cost = shop.order_chassis(registry, when, design, *count, reputation)?;
                self.check_room(registry, &shop)?;
                cost
            }
            _ => unreachable!("matched above"),
        };
        Ok(Some(Work {
            change: Change::Shop(Box::new(shop)),
            cost,
        }))
    }

    /// What something in the store would fetch if sold now, as far as the
    /// company knows its condition.
    pub fn sale_quote(&self, registry: &Registry, item: &SaleItem) -> Result<Money, CommandError> {
        let contract = matches!(item, &SaleItem::Gear(id)
            if self.plant.item(id).is_some_and(|g| g.care.contract));
        let live = contract || self.level_of(Skill::Chores) == Complexity::Technician;
        self.valued(registry, item, Look::Quote { live })
    }

    fn valued(
        &self,
        registry: &Registry,
        item: &SaleItem,
        look: Look,
    ) -> Result<Money, CommandError> {
        let (dead, pooled) = match *item {
            SaleItem::Gear(id) => (self.business.dead_drives(id), self.business.pooled(id)),
            _ => (Vec::new(), false),
        };
        require(!pooled, CommandError::SellFromPool)?;
        self.plant
            .resale(registry, &self.shop, item, look, self.tick(), &dead)
    }

    /// Takes what is sold out of the store, one thing at a time.
    fn prepare_sale(&self, registry: &Registry, items: &[SaleItem]) -> Result<Work, CommandError> {
        require(!items.is_empty(), CommandError::NothingToDo)?;
        require(items.len() <= MAX_SALE_ITEMS, CommandError::TooMuchAtOnce)?;
        let mut state = self.clone();
        for item in items {
            let quoted = state.sale_quote(registry, item)?;
            // The buyer's tests find what the company may not know of.
            let price = state.valued(registry, item, Look::Tested)?.min(quoted);
            let (goods, name, count) = state.plant.hand_over(registry, item)?;
            if let &SaleItem::Gear(id) = item {
                state.business.forget_server(id);
            }
            let line = SaleLine {
                goods,
                name,
                count,
                quoted,
                price,
            };
            state.shop.add_sale(state.tick(), line);
        }
        Ok(Work {
            change: Change::Whole(Box::new(state)),
            cost: Money::ZERO,
        })
    }

    /// Orders count against the store's room as soon as they are placed.
    fn check_room(&self, registry: &Registry, shop: &Shop) -> Result<(), CommandError> {
        if self.plant.is_roomy() {
            return Ok(());
        }
        let used = self.plant.store_used(registry, shop);
        let room = self.plant.store_capacity(registry, &self.campus);
        require(used <= room, CommandError::StorageFull)?;
        let coming: usize = shop.orders().iter().map(|o| o.count() as usize).sum();
        require(
            self.plant.gear().count() + coming <= MAX_GEAR,
            CommandError::TooMuchAtOnce,
        )
    }

    /// Electrical gear made for other mains is not sold here.
    fn check_region(&self, registry: &Registry, part: &Id) -> Result<(), CommandError> {
        let regions = registry
            .pdu
            .get(part)
            .map(|p| &p.spec.item.regions)
            .or_else(|| registry.panel.get(part).map(|p| &p.spec.item.regions))
            .or_else(|| registry.breaker.get(part).map(|p| &p.spec.item.regions))
            .or_else(|| registry.power_unit.get(part).map(|p| &p.spec.item.regions))
            .or_else(|| {
                registry
                    .cooling_unit
                    .get(part)
                    .map(|p| &p.spec.item.regions)
            });
        require(
            regions.is_none_or(|r| r.contains(self.plant.region())),
            CommandError::WrongRegion,
        )
    }

    /// Moves equipment in copies of the plant and the shop.
    fn moved(
        &self,
        registry: &Registry,
        plant: &mut Plant,
        shop: &mut Shop,
        placement: Placement,
    ) -> Result<(Money, MoveReport), CommandError> {
        // What clients have paid for stays where it is.
        let rented = self.business.spans_in(placement.gear).next().is_some();
        require(!rented, CommandError::RackRented)?;
        let when = (self.date(), self.tick());
        plant.relocate(registry, &self.campus, shop, when, placement)
    }

    /// What a move would do to the cables, if it can be done at all.
    pub fn move_report(&self, registry: &Registry, placement: Placement) -> Option<MoveReport> {
        let (mut plant, mut shop) = (self.plant.clone(), self.shop.clone());
        self.moved(registry, &mut plant, &mut shop, placement)
            .ok()
            .map(|(_, report)| report)
    }

    /// [`GameState::prepare`] for commands about equipment and cables.
    fn prepare_plant(
        &self,
        registry: &Registry,
        command: &Command,
    ) -> Result<Option<Work>, CommandError> {
        let mut plant = match command {
            Command::Install { .. }
            | Command::Remove { .. }
            | Command::Connect { .. }
            | Command::Disconnect { .. }
            | Command::ResetBreaker { .. }
            | Command::SwitchBreaker { .. }
            | Command::ResetMain { .. }
            | Command::SetLoadTest { .. }
            | Command::RenameRack { .. }
            | Command::Move { .. }
            | Command::OrderFuel { .. }
            | Command::SetFuelTopUp { .. }
            | Command::OrderUpkeep { .. }
            | Command::SetUpkeep { .. }
            | Command::SetChecks { .. }
            | Command::SetRunMode { .. }
            | Command::SetRotation { .. }
            | Command::SetServiceContract { .. }
            | Command::ReplaceCable { .. }
            | Command::TestCable { .. }
            | Command::MoveCircuit { .. }
            | Command::ReplaceCables { .. }
            | Command::SetBlanking { .. }
            | Command::SetRackWater { .. }
            | Command::SetRoomClimate { .. }
            | Command::RefitChassis { .. }
            | Command::CancelRefit { .. }
            | Command::SetNetOs { .. }
            | Command::GroupCables { .. }
            | Command::UngroupCables { .. }
            | Command::SetSpanningTree { .. }
            | Command::SetRootSwitch { .. }
            | Command::PairDevices { .. }
            | Command::CreateVlan { .. }
            | Command::RenameVlan { .. }
            | Command::DeleteVlan { .. }
            | Command::SetPortVlan { .. }
            | Command::SetTrunk { .. }
            | Command::SetVlanRange { .. }
            | Command::SetRules { .. }
            | Command::SetDhcpPool { .. }
            | Command::SetStaticAddress { .. }
            | Command::UnpairDevice { .. }
            | Command::Recable { .. } => self.plant.clone(),
            _ => return Ok(None),
        };
        let mut shop = self.shop.clone();
        let mut business = self.business.clone();
        let mut cost = Money::ZERO;
        match command {
            Command::Install { items } => {
                plant.install(registry, &self.campus, items)?;
                business.check_spaces(registry, &plant, items)?;
            }
            Command::Remove { gear } => {
                plant.remove(gear)?;
                business.check_racks(&plant)?;
            }
            Command::Connect { links } => {
                let when = (self.date(), self.tick());
                cost = plant.connect(registry, &self.campus, &mut shop, when, links)?;
            }
            Command::Disconnect { links } => plant.disconnect(links)?,
            Command::RefitChassis { gear, build } => {
                // What has to be bought has to be sold to this company.
                let reputation = self.business.trust(registry);
                if let Some(now) = plant.build_of(*gear) {
                    let trusted = beyond(build, now).iter().all(|part| {
                        let spare = Stock {
                            part: part.clone(),
                            length_m: 0,
                        };
                        plant.spare_count(&spare) > 0
                            || server::trusted_with(registry, part, reputation)
                    });
                    require(trusted, CommandError::NeedsReputation)?;
                }
                let when = (self.date(), self.tick());
                cost = plant.start_refit(registry, &self.campus, &mut shop, when, *gear, build)?;
            }
            &Command::CancelRefit { gear } => plant.cancel_refit(gear)?,
            Command::GroupCables { links } => plant.group_cables(registry, &self.campus, links)?,
            Command::UngroupCables { links } => plant.ungroup_cables(links)?,
            &Command::PairDevices { a, b } => plant.pair_devices(registry, a, b)?,
            Command::CreateVlan {
                number,
                name,
                purpose,
            } => plant.create_vlan(*number, name, *purpose)?,
            Command::RenameVlan { number, name } => plant.rename_vlan(*number, name)?,
            &Command::DeleteVlan { number } => plant.delete_vlan(number)?,
            &Command::SetPortVlan { gear, port, vlan } => {
                plant.set_port_vlan(registry, gear, port, vlan)?;
            }
            Command::SetTrunk { link, trunk } => plant.set_trunk(*link, trunk.clone())?,
            &Command::SetVlanRange { vlan, range } => plant.set_range(vlan, range)?,
            Command::SetRules { gear, rules } => plant.set_rules(registry, *gear, rules.clone())?,
            &Command::SetDhcpPool { vlan, pool } => plant.set_pool(vlan, pool)?,
            &Command::SetStaticAddress { gear, address } => {
                plant.set_static_address(gear, address)?;
            }
            &Command::UnpairDevice { gear } => plant.unpair_device(gear)?,
            &Command::SetSpanningTree { gear, on } => {
                plant.set_spanning_tree(registry, gear, on)?
            }
            &Command::SetRootSwitch { gear, root } => {
                plant.set_root_switch(registry, gear, root)?
            }
            Command::SetNetOs { gear, os } => {
                plant.set_net_os(registry, *gear, os.as_ref())?;
            }
            Command::ReplaceCables { links } => {
                let when = (self.date(), self.tick());
                cost = plant.replace_cables(registry, &self.campus, &mut shop, when, links)?;
                plant.claim();
            }
            Command::Recable { changes } => {
                let when = (self.date(), self.tick());
                cost = plant.recable(registry, &self.campus, &mut shop, when, changes)?;
            }
            &Command::Move { gear, place } => {
                let placement = Placement { gear, place };
                (cost, _) = self.moved(registry, &mut plant, &mut shop, placement)?;
                business.check_spaces(registry, &plant, &[placement])?;
            }
            &Command::ResetBreaker { link } => {
                let tripped = plant.link(link).is_some_and(|l| l.trip.tripped);
                require(tripped, CommandError::NothingToDo)?;
                plant.set_breaker(link, true)?;
            }
            &Command::SwitchBreaker { link, on } => plant.set_breaker(link, on)?,
            &Command::ResetMain { panel } => plant.reset_main(panel)?,
            &Command::SetLoadTest { gear, on } => plant.set_load_test(gear, on)?,
            Command::RenameRack { rack, name } => plant.rename_rack(*rack, name)?,
            &Command::OrderFuel { litres } => {
                cost = plant.order_fuel(registry, self.fuel_arrives(), litres)?;
                business.record_fuel(cost);
            }
            &Command::SetFuelTopUp { below } => plant.set_top_up(below)?,
            &Command::OrderUpkeep { gear, job } => {
                plant.order_upkeep(registry, gear, job)?;
                cost = self.upkeep_cost(registry, gear, job);
                business.record_upkeep(cost);
            }
            &Command::SetUpkeep { gear, every } => plant.set_upkeep(registry, gear, every)?,
            &Command::SetChecks { gear, every } => plant.set_checks(registry, gear, every)?,
            &Command::SetRunMode { gear, mode } => plant.set_run_mode(registry, gear, mode)?,
            &Command::SetRotation { tile, on } => {
                let level = self.level_of(Skill::Cooling);
                plant.set_rotation(registry, &self.campus, tile, on, level)?;
            }
            &Command::SetServiceContract { gear, on } => {
                plant.set_contract(registry, gear, on)?;
            }
            &Command::ReplaceCable { link } => {
                let when = (self.date(), self.tick());
                cost = plant.replace_cable(registry, &self.campus, &mut shop, when, link)?;
                plant.claim();
            }
            &Command::TestCable { link } => plant.test_cable(link)?,
            &Command::SetBlanking { rack, fitted } => {
                // The panels are paid for as they go in, and kept.
                if fitted {
                    cost = Money::from_units(plant.blanking_price(registry, rack));
                    business.record_upkeep(cost);
                }
                plant.set_blanking(rack, fitted)?;
            }
            Command::SetRackWater { rack, part } => {
                plant.set_rack_water(registry, *rack, part.as_ref())?;
                // Paid for as it goes on, and goes with the rack.
                if let Some(part) = part {
                    let listing = registry.cooling_unit.get(part).map(|e| &e.spec.listing);
                    let price = listing.map_or(0, |l| l.price);
                    cost = shop.charged(Money::from_units(price));
                    business.record_upkeep(cost);
                }
            }
            &Command::MoveCircuit { link, slot } => plant.move_circuit(registry, link, slot)?,
            &Command::SetRoomClimate { tile, climate } => {
                let level = self.level_of(Skill::Cooling);
                plant.set_room_climate(registry, &self.campus, tile, climate, level)?;
            }
            _ => unreachable!("matched above"),
        }
        business.check_tickets(&plant);
        Ok(Some(Work {
            change: Change::Plant(Box::new((plant, shop, business))),
            cost,
        }))
    }
}
