# Bluetooth: verified on real hardware

Observed with `feder-probe bluetooth` and the tray log on 2026-11-27.
Windows 11 (build 26100), Realtek Bluetooth 5 adapter. Unverified research
lives in `docs/research/bluetooth.md`.

## Battery and connection state (no vendor protocol)

| Fact | Detail |
|---|---|
| Battery key | `{104EA319-6EE2-4701-BD47-8DDBF425BBE5}`, pid 2, `DEVPROP_TYPE_BYTE`, percent. EarFun Free Pro 3: 100 %, MOMENTUM 4: 40 %. |
| Where it lives | Only on the hands-free node `BTHENUM\{0000111E-…}` ("… Hands-Free AG"). Not on the main node, A2DP/AVRCP nodes or audio endpoints. |
| Update time | Same GUID, pid 7, `DEVPROP_TYPE_FILETIME`. Set right after connecting (EarFun: 1 s after the connection). |
| Connected flag | `{83DA6326-97A6-4088-9453-A1923F573B29}`, pid 15, `DEVPROP_TYPE_BOOLEAN`. True on the main node `BTHENUM\DEV_…` and on the audio endpoints; false on the service nodes. |
| Grouping | All nodes of one headset share `DEVPKEY_Device_ContainerId`. |
| Dual-mode devices | MOMENTUM 4 has a Classic main node (`BTHENUM\DEV_…`) and an LE main node (`BTHLE\DEV_…`) in the same container. While playing audio, only the Classic node is connected, so "connected" must be the OR of all main nodes. |
| Disconnected devices | On this machine the nodes of a disconnected Classic headset are not present: `CM_Get_Device_ID_List` with `CM_GETIDLIST_FILTER_PRESENT` no longer lists them (EarFun in its case, MOMENTUM 4 switched off). They reappear on reconnect with the same container ID. |

## Change notifications

`DevCreateObjectQuery` on `DevObjectTypeDevice` with `DevQueryFlagUpdateResults`,
filter `DEVPKEY_Device_EnumeratorName` = `BTHENUM` or `BTHLE`, requested
properties: connected flag and battery.

| Event | Observed |
|---|---|
| Earbuds into the case | Device removed in the tray within about a second (13:39:27). |
| Earbuds out of the case | Device back (13:39:39). |
| MOMENTUM 4 switched off, EarFun connected | Removed 13:44:50, EarFun added 13:45:01. |
| Battery level changes | **Reported immediately** (13:56:32–13:56:58: four notifications, each followed by a new level). The 3-minute re-read is only a fallback. |
| EarFun level alternates | Within seconds the EarFun reported 100, 90, 100, 90 % — most likely the left and right earbud taking turns. Feder shows the lowest level of the last 2 minutes (`feder_bt::SMOOTHING_WINDOW`); after that change the tray stayed at 90 %. |
