"""Constants for Roost File Manager."""

DOMAIN = "roost_file_manager"
CONF_KEY = "key"

# Events fired on the Home Assistant event bus (the App's event type is added after the prefix).
EVENT_PREFIX = "roost_file_manager_"
EVENT_TYPES = ("file_added", "upload_done", "share_downloaded", "rule_done")

SENSOR_INTERVAL = 300  # seconds between storage readings
EVENT_INTERVAL = 10  # seconds between checks for new events
