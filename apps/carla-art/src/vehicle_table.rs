//! Which Blueprint package holds each vehicle of `assets/vehicles/carla-vehicles.json`.
//!
//! The catalogue is keyed by generic ids and keeps the CARLA blueprint id only
//! as provenance. The tarball names its vehicle Blueprints by folder, so this
//! editorial table (checked by the bounding box of every vehicle against the
//! catalogue) says which `BP_*` package backs each catalogue row.

/// `(catalogue id, tarball path of the vehicle Blueprint without extension)`.
pub const VEHICLE_BLUEPRINTS: &[(&str, &str)] = &[
    ("ambulance", "Blueprints/Vehicles/Ambulance/BP_Ambulance"),
    (
        "city-bicycle",
        "Blueprints/Vehicles/2Wheeled/LeisureBike/BP_LeisureBike",
    ),
    (
        "city-hatchback",
        "Blueprints/Vehicles/NissanMicra/BP_NissanMicra",
    ),
    (
        "classic-van",
        "Blueprints/Vehicles/VolkswagenT2/BP_Van_VolkswagenT2",
    ),
    (
        "classic-van-newer-generation",
        "Blueprints/Vehicles/Volkswagen_T2_2021/BP_Volkswagen_T2_2021",
    ),
    (
        "compact-hatchback",
        "Blueprints/Vehicles/SeatLeon/BP_SeatLeon",
    ),
    (
        "cross-bicycle",
        "Blueprints/Vehicles/2Wheeled/CrossBike/BP_CrossBike",
    ),
    (
        "crossover-suv",
        "Blueprints/Vehicles/AudiETron/BP_Audi_Etron",
    ),
    (
        "cruiser-motorbike",
        "Blueprints/Vehicles/2Wheeled/Harley/BP_Harley",
    ),
    (
        "electric-pickup",
        "Blueprints/Vehicles/Cybertruck/BP_Cybertruck",
    ),
    ("electric-sedan", "Blueprints/Vehicles/Tesla/BP_TeslaM3"),
    (
        "executive-sedan",
        "Blueprints/Vehicles/LincolnMKZ2017/BP_LincolnMKZ",
    ),
    (
        "executive-sedan-newer-generation",
        "Blueprints/Vehicles/LincolnMKZ2020/BP_Lincoln2020",
    ),
    ("fire-truck", "Blueprints/Vehicles/FireTruck/BP_FireTruck"),
    (
        "full-size-sedan",
        "Blueprints/Vehicles/ChevroletImpala/BP_ChevroletImpala",
    ),
    (
        "full-size-suv",
        "Blueprints/Vehicles/NissanPatrol2021/BP_NissanPatrol2021",
    ),
    (
        "hybrid-liftback",
        "Blueprints/Vehicles/ToyotaPrius/BP_ToyotaPrius",
    ),
    (
        "large-sedan",
        "Blueprints/Vehicles/Ford_Crown/BP_Ford_Crown",
    ),
    ("large-van", "Blueprints/Vehicles/Sprinter/BP_Sprinter"),
    (
        "light-cab-over-truck",
        "Blueprints/Vehicles/CarlaCola/BP_CarlaCola",
    ),
    ("luxury-coupe", "Blueprints/Vehicles/Mercedes/BP_Mercedes"),
    (
        "luxury-coupe-newer-generation",
        "Blueprints/Vehicles/MercedesCCC/BP_MercedesCCC",
    ),
    ("microcar", "Blueprints/Vehicles/BmwIsetta/BP_BmwIsetta"),
    (
        "mid-size-suv",
        "Blueprints/Vehicles/NissanPatrol/BP_Nissan_Patrol",
    ),
    ("muscle-coupe", "Blueprints/Vehicles/Mustang/BP_Mustang66"),
    (
        "off-road-suv",
        "Blueprints/Vehicles/JeepWranglerRubicon/BP_JeepWranglerRubicon",
    ),
    (
        "police-sedan",
        "Blueprints/Vehicles/DodgeChargerPolice/BP_DodgeCharger",
    ),
    (
        "police-sedan-newer-generation",
        "Blueprints/Vehicles/DodgeCharger2020/ChargerCop/BP_ChargerCop2020",
    ),
    (
        "road-bicycle",
        "Blueprints/Vehicles/2Wheeled/RoadBike/BP_RoadBike",
    ),
    ("scooter", "Blueprints/Vehicles/2Wheeled/Vespa/BP_Vespa"),
    ("small-hatchback", "Blueprints/Vehicles/Mini/BP_Mini"),
    (
        "small-hatchback-newer-generation",
        "Blueprints/Vehicles/Mini2021/BP_Mini2021",
    ),
    (
        "sport-motorbike",
        "Blueprints/Vehicles/2Wheeled/KawasakiNinja/BP_KawasakiNinja",
    ),
    (
        "sport-sedan",
        "Blueprints/Vehicles/DodgeCharger2020/Charger2020/BP_Charger2020",
    ),
    ("sports-coupe", "Blueprints/Vehicles/AudiTT/BP_AudiTT"),
    (
        "station-wagon",
        "Blueprints/Vehicles/BmwGrandTourer/BP_BmwGranTourer",
    ),
    (
        "subcompact-hatchback",
        "Blueprints/Vehicles/AudiA2/BP_AudiA2",
    ),
    (
        "supermini-hatchback",
        "Blueprints/Vehicles/CitroenC3/BP_CitroenC3",
    ),
    (
        "supersport-motorbike",
        "Blueprints/Vehicles/2Wheeled/Yamaha/BP_Yamaha",
    ),
];

/// The tarball path of a catalogue row's Blueprint, if the table knows it.
pub fn blueprint_of(id: &str) -> Option<&'static str> {
    VEHICLE_BLUEPRINTS
        .iter()
        .find(|(row, _)| *row == id)
        .map(|(_, path)| *path)
}

/// The skeletal mesh of a vehicle whose Blueprint does not name it: the city bicycle's Blueprint
/// only references its rider, the rig of the bicycle itself is set by a template that is not part
/// of the package. Same `/Game/Carla/...` package form as the Blueprint references.
pub fn skeletal_override(id: &str) -> Option<&'static str> {
    match id {
        "city-bicycle" => Some("/Game/Carla/Static/Bicycle/LeisureBike/LeisureBikeRig"),
        _ => None,
    }
}
