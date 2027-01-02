## The assistant in the search bar and on the new tab page.

assistant-ask-ai = Ask AI
assistant-hide-chat = Hide the chat
# The key that turns the search into a chat.
assistant-tab-key = Tab
assistant-placeholder = Ask anything
# The name of the field, which is read out when the search turns into a chat.
assistant-chat-field = Chat with AI. Press Escape to go back to the search.

assistant-summarize-page = Summarize this page
assistant-study-cards = Make study cards from this page
assistant-search-instead = Search for “{ $text }”

# Under the question while no provider is connected.
assistant-choose-provider = Choose what answers. Your question stays here.
assistant-connect-installed = Use { $name }
assistant-connect-sign-in = Sign in with { $name }
assistant-installing = Getting the assistant ready: { $progress }%
assistant-preparing = Getting the assistant ready…
assistant-unavailable = The assistant isn't available right now.

assistant-leave-out-page = Leave this page out
assistant-send = Send
assistant-model = Model
assistant-model-current = Model: { $model }
# How much thought the model gives to an answer.
assistant-effort = Reasoning
# Stands beside the level that the model uses by itself.
assistant-effort-default = Default
assistant-no-efforts = This model has no levels.

# The menu behind the model button.
assistant-search-models = Search models…
assistant-favorites = Favorites
assistant-no-favorites = Star a model to keep it here.
assistant-favorite-add = Add { $model } to your favorites
assistant-favorite-remove = Remove { $model } from your favorites
assistant-add-provider = Add a provider
# The shown chat stays with the provider it started with.
assistant-provider-other-chat = { $name }: start a new chat to use it
# A keyboard shortcut.
assistant-model-shortcut = Ctrl+{ $number }
assistant-show-more-models = Show more
assistant-show-fewer-models = Show less
assistant-no-models = No models found

# What chats may do by themselves, in that menu and in Settings.
assistant-permissions-section = What chats may do
assistant-permissions = Permissions
assistant-permissions-help = How much chats do before they ask you.
assistant-permissions-current = Permissions: { $level }
assistant-level-read-only = Read only
assistant-level-read-only-help = Reads and searches. Changes nothing.
assistant-level-ask-first = Ask first
assistant-level-ask-first-help = Asks before it opens sites or acts on a page.
assistant-level-auto = Auto
assistant-level-auto-help = Acts on its own. Asks before it sends, buys or deletes.
assistant-level-full-access = Full access
assistant-level-full-access-help = Never asks, except for passwords and payments.

# What a new tab's search bar starts with, on the General page of Settings.
assistant-new-tab-start = New tabs start with
assistant-new-tab-start-help = Press Tab to switch between the two at any time.
assistant-new-tab-search = Search
assistant-new-tab-chat = AI chat
assistant-new-tab-last-used = What you used last

# How far connecting a provider is.
assistant-download-size = Downloads { $size } once
assistant-setup-downloading = Downloading { $name }…
assistant-setup-downloading-percent = Downloading { $name }: { $progress }%
assistant-setup-unpacking = Getting { $name } ready…
assistant-setup-signing-in = Sign in to { $name } in the tab that opened.
assistant-setup-stop = Stop connecting { $name }
assistant-setup-cancel = Cancel
assistant-problem-other = { $name } couldn't be connected. Try again.
# $reason is a whole sentence from the provider or its program.
assistant-problem-reason = { $name } couldn't be connected. { $reason }
assistant-problem-offline = { $name } couldn't be downloaded. Check your internet connection.
assistant-problem-no-space = There isn't enough space on this computer for { $name }.
assistant-problem-not-verified = The download of { $name } was damaged or changed, so it was deleted.
assistant-problem-timed-out = Signing in to { $name } took too long. Try again.
assistant-problem-not-eligible = This { $name } account can't be used in other programs.

## The AI page of Settings.

assistant-page = AI
assistant-page-help = Ask questions in the search bar and on the new tab page.
assistant-use = Use AI
assistant-use-help = Questions, and what a chat reads, go to the provider you connect.

assistant-providers = Providers
assistant-providers-help = Connect a program or an account that answers your questions.
assistant-provider-connected = Connected
# The sandbox keeps a program away from the user's files and other programs.
assistant-provider-connected-open = Connected. Runs outside Krypton's sandbox.
assistant-provider-open = Runs outside Krypton's sandbox, with your own access to this computer
assistant-provider-use = Use
assistant-provider-sign-in = Sign in
assistant-provider-retry = Try again
# Above the providers, with the reason below it.
assistant-problem = Something went wrong
assistant-providers-retry = Ask the providers again
assistant-provider-disconnect = Disconnect
assistant-provider-disconnect-name = Disconnect { $name }

assistant-answers = Answers
assistant-visual-answers = Show cards, pictures and drawings
assistant-visual-answers-help = Such as study cards, timelines and charts.
assistant-visuals-automatic = When they help
assistant-visuals-on-request = When you ask for them
assistant-visuals-off = Never
assistant-suggest-prompts = Suggest what to ask next
assistant-suggest-prompts-help = A small, fast model of your provider offers questions after an answer.

assistant-programs = Programs on this computer
assistant-program-access = Let AI programs ask to use Krypton
assistant-program-access-help = You approve each program before it can read or do anything.
# What a program in the list can do now. $name is who signed the program.
assistant-program-signer = Signed by { $name }.
assistant-program-asks-first = Has Krypton's tools. Asks you before its first use.
assistant-program-no-tools = Add Krypton's tools to let it use the browser.
assistant-program-by-hand = Add Krypton's tools in the program's own settings.
assistant-program-tools-failed = Its settings couldn't be changed. Try again.
assistant-program-add = Add
assistant-program-add-name = Add Krypton's tools to { $name }
assistant-program-remove = Remove
assistant-program-remove-name = Remove Krypton's tools from { $name }
assistant-program-changing = Changing…
# The program is always allowed, and the button takes that back.
assistant-program-forget = Ask again
assistant-program-forget-name = Ask again before { $name } uses Krypton
assistant-program-access-of = What { $name } can do
assistant-program-other = Another program
assistant-program-other-help = Copy Krypton's tools for the MCP settings of any other AI program.
assistant-program-copy = Copy
assistant-program-copy-name = Copy Krypton's tools for another program
assistant-program-connected = Connected
# $activity is what the program does now, such as "Reading example.com".
assistant-program-connected-doing = Connected. { $activity }
assistant-suggest-hand-over = Suggest handing over long tasks
assistant-suggest-hand-over-help = Krypton offers to continue in your own AI program when that fits better.
assistant-program-stop = Stop
# The bar over the page while a program uses the browser.
assistant-program-uses = { $name } is using Krypton
# $count is how many other programs do.
assistant-programs-use = { $count ->
    [one] { $name } and one more program are using Krypton
   *[other] { $name } and { $count } more programs are using Krypton
}
assistant-program-hide = Hide until it connects again
assistant-program-stop-name = Stop { $name }

assistant-chats = Chats
assistant-keep-chats = Keep chats
assistant-keep-chats-help = Chats are saved on this computer, so you can go on with them later.
assistant-delete-after = Delete chats after
assistant-delete-after-help = Counts from the last message.
assistant-delete-never = Never
assistant-delete-days = { $days ->
    [one] 1 day
   *[other] { $days } days
}
assistant-delete-chats = Delete all chats
assistant-delete-chats-help = Removes every saved chat from this computer.
assistant-delete = Delete
assistant-delete-question = Delete all chats?
assistant-delete-warning = They can't be restored.

## The chat beside a page, and the one that fills a new tab.

# Names the field for screen readers.
assistant-question-field = Message. Press Escape to go back to the page.
assistant-greeting = What can I help you with?
assistant-new-chat = New chat
assistant-saved-chats = Saved chats
assistant-open-in-tab = Open in a tab
assistant-show-beside = Show beside a page
assistant-close-chat = Close
# The edge between the page and the chat, which can be dragged.
assistant-resize-chat = Resize the chat
assistant-stop = Stop
assistant-add-page = Add this page
assistant-add-page-help = Your next message can use what this page says.
assistant-leave-out-tab = Leave out { $title }
# The button that lists the open tabs, and that list.
assistant-add-tabs = Add open tabs
assistant-search-tabs = Search open tabs…
assistant-no-tabs = No tabs found
assistant-suggestions-turn-off = Stop suggesting questions
assistant-suggestions-off = Krypton won't suggest questions anymore.
assistant-undo = Undo

## Cards that ask the user before the assistant goes on.

# How many of these cards wait, the one on screen included.
assistant-request-count = 1 of { $count }
assistant-allow = Allow
assistant-deny = Don't allow
assistant-allow-once = Allow once
assistant-allow-site = Always allow this site
assistant-allow-always = Always allow
assistant-allow-in-chat = Allow in this chat
# Gives the page back to the assistant after the user did a step by hand.
assistant-continue = Continue
assistant-share = Share
assistant-keep-private = Don't share
assistant-others-wrote = Other people wrote some of this page. It could try to mislead the assistant.
assistant-same-code = Allow it only if the program shows the same code.

## The card that hands a chat's task to a program on this computer.

assistant-hand-over-title = Continue in { $name }?
assistant-hand-over = Continue in { $name }
assistant-hand-over-suggested = This task needs files or programs on your computer, which a chat can't reach.
# In the model menu. Opens the card.
assistant-hand-over-to = Hand over to…
# Under the choice of what the program may do in Krypton.
assistant-hand-over-risk = Krypton limits what it does in the browser, not what it does on your computer.
assistant-hand-over-starting = Starting…
assistant-hand-over-failed = { $name } didn't start. Try again.
assistant-hand-over-none = No AI program was found
assistant-hand-over-none-help = Install one, such as Claude Code or Codex, to hand it a task.
assistant-hand-over-task = What { $name } gets. You can change it.
assistant-hand-over-task-field = Task
assistant-hand-over-folder = Works in { $folder }
assistant-change-folder = Change
assistant-stay-here = Stay here
# What a program may do in Krypton.
assistant-access-reads = Read only
assistant-access-asks = Ask first
assistant-access-acts = Auto
assistant-access-reads-help = It can read pages, and changes nothing.
assistant-access-asks-help = It asks you before it clicks, types or opens a new site.
assistant-access-acts-help = It reads, clicks and types by itself. It asks before it sends, buys or deletes something.
