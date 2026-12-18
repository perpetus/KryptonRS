## Task Manager, site permissions and permission requests.

browser-tools-column-name = Task
browser-tools-column-memory = Memory footprint
browser-tools-column-cpu = CPU
browser-tools-column-network = Network
browser-tools-column-process = Process ID
browser-tools-filter-tabs-and-extensions = Tabs and extensions
browser-tools-filter-browser = Browser
browser-tools-filter-all = All
browser-tools-use-default = Use default
browser-tools-allow = Allow
browser-tools-block = Block
browser-tools-ask = Ask
browser-tools-allow-for-session = Allow for session
browser-tools-task-manager = Task Manager
browser-tools-site-permissions = Site permissions
browser-tools-close-site-information = Close site information
browser-tools-search-tasks = Search tasks
browser-tools-search-permissions = Search sites or permissions
browser-tools-end-process = End process
browser-tools-reset-permissions = Reset permissions
# Appears on its own line under the requesting site's origin.
browser-tools-permission-prompt-title = wants to
browser-tools-allow-once = Allow this time
browser-tools-allow-always = Allow on every visit
browser-tools-block-request = Don't allow
browser-tools-task-category = Task category
browser-tools-browser-tasks = Browser tasks
browser-tools-no-matching-tasks = No matching tasks
browser-tools-no-matching-permissions = No matching site permissions
browser-tools-close-permission-request = Close permission request
browser-tools-embedded-origin = Embedded in

# English follows the source's fixed plural wording, including at a count of one.
browser-tools-task-status =
    { $total ->
       *[other] { $visible } of { $total } tasks
    }
browser-tools-task-status-with-profile = { browser-tools-task-status } · { $profile }
browser-tools-permission-status =
    { $count ->
       *[other] { $count } permissions
    }

browser-tools-byte = B
browser-tools-kibibyte = KiB
browser-tools-mebibyte = MiB
# $amount is the formatted number and $unit is a translated binary-unit abbreviation.
browser-tools-size = { $amount } { $unit }
browser-tools-rate = { $amount } { $unit }/s
browser-tools-cpu-percent = { $amount }%
browser-tools-cpu-unavailable = —
