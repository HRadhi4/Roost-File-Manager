"""Storage sensors: free and used space, the recycle bin, share links, running tasks and folder sizes."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass

from homeassistant.components.sensor import SensorDeviceClass, SensorEntity, SensorEntityDescription, SensorStateClass
from homeassistant.const import PERCENTAGE, EntityCategory, UnitOfInformation
from homeassistant.core import HomeAssistant
from homeassistant.helpers.device_registry import DeviceEntryType, DeviceInfo
from homeassistant.helpers.entity_platform import AddConfigEntryEntitiesCallback
from homeassistant.helpers.update_coordinator import CoordinatorEntity

from . import RoostConfigEntry
from .const import DOMAIN


@dataclass(frozen=True, kw_only=True)
class RoostSensorDescription(SensorEntityDescription):
    value: Callable[[dict], float | int | None]


def _bytes(**kw) -> dict:
    return {
        "device_class": SensorDeviceClass.DATA_SIZE,
        "native_unit_of_measurement": UnitOfInformation.BYTES,
        "suggested_unit_of_measurement": UnitOfInformation.GIGABYTES,
        "suggested_display_precision": 1,
        "state_class": SensorStateClass.MEASUREMENT,
        **kw,
    }


SENSORS = (
    RoostSensorDescription(key="free", translation_key="free", value=lambda d: d.get("free"), **_bytes()),
    RoostSensorDescription(key="used", translation_key="used", value=lambda d: d.get("used"), **_bytes()),
    RoostSensorDescription(
        key="used_percent",
        translation_key="used_percent",
        native_unit_of_measurement=PERCENTAGE,
        state_class=SensorStateClass.MEASUREMENT,
        suggested_display_precision=0,
        value=lambda d: round(d["used"] / d["total"] * 100, 1) if d.get("total") else None,
    ),
    RoostSensorDescription(key="bin_size", translation_key="bin_size", value=lambda d: d.get("bin_size"), **_bytes(suggested_unit_of_measurement=UnitOfInformation.MEGABYTES)),
    RoostSensorDescription(key="bin_items", translation_key="bin_items", state_class=SensorStateClass.MEASUREMENT, value=lambda d: d.get("bin_items")),
    RoostSensorDescription(key="share_links", translation_key="share_links", state_class=SensorStateClass.MEASUREMENT, value=lambda d: d.get("share_links")),
    RoostSensorDescription(
        key="tasks_running", translation_key="tasks_running", entity_category=EntityCategory.DIAGNOSTIC, value=lambda d: d.get("tasks_running")
    ),
)


async def async_setup_entry(hass: HomeAssistant, entry: RoostConfigEntry, async_add_entities: AddConfigEntryEntitiesCallback) -> None:
    coordinator = entry.runtime_data.coordinator
    entities: list[SensorEntity] = [RoostSensor(coordinator, entry, d) for d in SENSORS]
    for folder in (coordinator.data or {}).get("folders", []):
        entities.append(FolderSensor(coordinator, entry, folder["id"], folder["label"]))
    async_add_entities(entities)


class _Base(CoordinatorEntity, SensorEntity):
    _attr_has_entity_name = True

    def __init__(self, coordinator, entry: RoostConfigEntry) -> None:
        super().__init__(coordinator)
        self._attr_device_info = DeviceInfo(
            identifiers={(DOMAIN, entry.entry_id)},
            name="Roost File Manager",
            manufacturer="Roost",
            entry_type=DeviceEntryType.SERVICE,
            sw_version=(coordinator.data or {}).get("version"),
        )


class RoostSensor(_Base):
    entity_description: RoostSensorDescription

    def __init__(self, coordinator, entry: RoostConfigEntry, description: RoostSensorDescription) -> None:
        super().__init__(coordinator, entry)
        self.entity_description = description
        self._attr_unique_id = f"{entry.entry_id}_{description.key}"

    @property
    def native_value(self):
        return self.entity_description.value(self.coordinator.data or {})


class FolderSensor(_Base):
    """How much one folder (Media, Share, Backups…) holds."""

    _attr_translation_key = "folder_size"
    _attr_device_class = SensorDeviceClass.DATA_SIZE
    _attr_native_unit_of_measurement = UnitOfInformation.BYTES
    _attr_suggested_unit_of_measurement = UnitOfInformation.GIGABYTES
    _attr_suggested_display_precision = 2
    _attr_state_class = SensorStateClass.MEASUREMENT

    def __init__(self, coordinator, entry: RoostConfigEntry, folder_id: str, label: str) -> None:
        super().__init__(coordinator, entry)
        self._folder = folder_id
        self._attr_unique_id = f"{entry.entry_id}_folder_{folder_id}"
        self._attr_translation_placeholders = {"folder": label.replace("Share folder", "Share")}

    def _me(self) -> dict:
        return next((f for f in (self.coordinator.data or {}).get("folders", []) if f["id"] == self._folder), {})

    @property
    def native_value(self):
        return self._me().get("size")

    @property
    def extra_state_attributes(self):
        return {"files": self._me().get("files"), "folder": self._folder}
