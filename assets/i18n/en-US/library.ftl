## Library panels, section filters and history dates.

library-library = Library
library-media = Media
library-downloads = Downloads
library-boosts = Boosts
library-spaces = Spaces
library-history = History
library-close = Close library
library-media-opt-in-title = Your Media in the Library
library-media-opt-in-body = Quickly grab screenshots, images and videos from your computer by showing them in the Krypton Library.
library-media-opt-in-button = Show Media
library-media-opt-in-note = Media never leaves your computer and is not viewable by anyone but you.
library-media-loading = Looking for media…
library-media-empty = No media found
library-media-close = Close preview
library-media-previous = Previous file
library-media-next = Next file
# Opens the file in the app that Windows uses for it, such as Photos.
library-media-open-in = Open in { $app }
library-media-open = Open
library-downloads-empty = No downloads found
library-boosts-empty = No boosts yet
library-history-empty = No history found
library-routing = Routing
library-search-routes = Search routes
library-new = New
library-routing-empty = Routes send links to the Space you keep them in. Add one for a site you always open in the same place.
library-routing-no-results = No routes found
library-search-downloads = Search Downloads…
library-search-boosts = Search Boosts…
library-search-history = Search History…
library-search-media = Search Media…
library-filter = Filter
library-no-matches = No results match your search.
library-forget-page = Remove from history
library-reopen-page = Reopen page
library-delete-boost = Delete boost
library-enable-boost = Enable boost
library-today = Today
# The month is a localized abbreviation. Day and year are preformatted strings.
library-older-date = { $month } { $day }, { $year }
library-month-jan = Jan
library-month-feb = Feb
library-month-mar = Mar
library-month-apr = Apr
library-month-may = May
library-month-jun = Jun
library-month-jul = Jul
library-month-aug = Aug
library-month-sep = Sep
library-month-oct = Oct
library-month-nov = Nov
library-month-dec = Dec
library-yesterday = Yesterday
library-days-ago =
    { $count ->
        [one] { $count } day ago
       *[other] { $count } days ago
    }
library-weeks-ago =
    { $count ->
        [one] { $count } week ago
       *[other] { $count } weeks ago
    }
library-when = When was it visited?
library-any-time = Any time
library-last-7-days = This Week
library-last-30-days = This Month
library-sort = Sort by
library-sort-date = By Date
library-sort-site = By Site
library-sort-most-visited = By Most Visited
library-sort-last-visited = By Last Visited
library-source = What to look through
library-archive = Closed tabs
library-clear-site = Show all sites
library-file-type = File type
library-all-file-types = All file types
library-other-files = Other
library-files-images = Images
library-files-videos = Video
library-files-audio = Audio
library-files-documents = Documents
library-files-archives = Archives
library-files-apps = Apps
library-folder = Where to look
library-all-folders = All folders
library-clear-downloads = Clear all downloads
library-clear-downloads-title = Clear finished downloads?
library-clear-downloads-help = Files stay on your device. Active and paused downloads stay in the list.
library-delete-site = Delete history from this site
library-delete-site-help = Removes all visits to this site from History.
library-delete-entry = Delete this entry?
library-delete-action = Delete
library-delete-entry-help = This entry will be removed from the list.
library-delete-archive = Delete closed tab?
library-delete-archive-help = This tab will no longer be available in Closed tabs.
library-history-failed = History could not be loaded.
library-history-loading = Loading…
library-archive-empty = No closed tabs
library-space-options = More options
library-change-space-theme = Change theme
library-move-space = Drag to reorder
# Accessible name of the column of section tabs.
library-sections = Library sections
# Footer button that lets people hide or show section tabs.
library-customize = Choose tabs
library-tab-remove = Take this tab out
library-tab-restore = Put this tab back
library-filter-done = Done
library-filter-history = Filter History…
library-filter-downloads = Filter Downloads…
library-filter-media = Filter Media…
library-downloads-when = When was it downloaded?
library-more-options = More options
# Toast after a page was opened without leaving the Library.
library-opened-in-background = Opened tab in a new tab
library-download-cancel = Cancel download
library-download-show = { SYSTEM() ->
    [windows] Show in File Explorer
    [macos] Show in Finder
   *[other] Show in folder
}
library-download-retry = Retry download
library-route-new-title = New route
library-route-edit-title = Edit route
library-route-when = When the link
library-route-contains = Contains
library-route-exact = Is Exactly
library-route-regex = RegEx
# A rule that matches the whole site, kept from routes made earlier.
library-route-domain = Is On
library-route-open-in = Open it in
library-route-most-recent = Most recent Space
library-route-cancel = Cancel
library-route-add = Add route
library-route-save = Save route
library-route-remove = Remove route
library-route-rejected = This route could not be saved. Check the link and try again.
library-space-icon = Change icon
library-space-rename = Rename Space
library-space-create = New Space
library-boost-edit = Edit Boost
# Full time of a visit. The month is a localized abbreviation; the other
# numbers are preformatted strings.
library-visit-time =
    { $half ->
        [am] { $month } { $day }, { $year }, { $hour }:{ $minute } AM
       *[pm] { $month } { $day }, { $year }, { $hour }:{ $minute } PM
    }
