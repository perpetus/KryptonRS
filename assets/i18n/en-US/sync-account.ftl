## Sync over the internet: signing in, sync words and approving a device.

sync-sign-in = Sign in to sync
sync-sign-in-help = An account only says who you are. It can't open your synced data.
sync-passkey = Passkey
sync-passkey-help = Use your face, fingerprint or PIN. A passkey can also open your data on a new device.
sync-passkey-action = Use a passkey
sync-google = Google
sync-google-help = Google confirms that it's you. Krypton doesn't ask for your name or address.
sync-google-action = Continue in a tab
# For screen readers.
sync-google-label = Sign in with Google
sync-email = Email
sync-email-help = Krypton sends you a link, and doesn't keep your address.
sync-email-hint = name@example.com
sync-email-field = Email address
sync-email-action = Send link

sync-without-account = Without an account
sync-words = Sync words
sync-words-help = You get a list of words. They are the only way to your data, so keep them safe.
sync-words-start = Get words
sync-words-enter = I have words
sync-words-enter-title = Enter your sync words
sync-words-enter-help = Type or paste the words from your other device, in the same order.
sync-words-count = { $count ->
    [one] { $count } word
   *[other] { $count } words
}
sync-words-open = Turn on

sync-passkey-open = Use your passkey
sync-passkey-open-help = Go on in the window that just opened.
sync-google-open = Sign in with Google
sync-google-open-help = Go on in the tab that just opened. Krypton continues here by itself.
sync-email-sent = Check your email
sync-email-sent-help = Open the link that Krypton just sent you.
# The name is the address that the link went to.
sync-email-sent-to = Open the link that Krypton just sent to { $name }.
sync-email-again = Send again
sync-email-other = Use another address

sync-account = Account
sync-account-passkey = Signed in with a passkey
sync-account-google = Signed in with Google
sync-account-email = Signed in with email
sync-account-words = No account. Your sync words are the only way in.
sync-account-other = Use another way

sync-open = Open your synced data
sync-open-account = This account already has synced data. It's encrypted, so signing in isn't enough to open it.
sync-open-passkey-help = Use a passkey that you added on another device.
sync-open-device = Another device
sync-open-device-help = Allow this one on a device that already syncs.
sync-open-device-action = Ask
# For screen readers.
sync-open-device-label = Ask another device
sync-asked = Allow this device
sync-asked-help = On your other device, open Settings › Sync and choose this number.
sync-start-over = Can't open it?
sync-start-over-help = Without a passkey, another device or your sync words, nobody can. You can delete the old data and start again.
sync-start-over-action = Start over

sync-delete-action = Delete online data
# For screen readers.
sync-delete-label = Delete your synced data and account from the server
sync-delete-question = Delete your synced data and account?
sync-delete-help = Krypton deletes them from its server for good, and sync stops on all your devices. Everything on your devices stays.
sync-delete-confirm = Delete

sync-request = New device
# The name is the device's own name.
sync-request-question = Let { $name } sync?
sync-request-help = Choose the number that it shows. If you aren't setting up a device right now, don't allow it.
# For screen readers.
sync-request-number = Allow the device that shows { $number }
sync-request-deny = Don't allow

sync-turn-on-online-join-help = Settings come from your synced data. Spaces and Essentials on this device are added to it.
sync-turn-off-online-help = Everything stays on this device and in your synced data. To turn sync on again, sign in and open your data.
sync-turn-off-words-help = Everything stays on this device and in your synced data. To turn sync on again, you need your sync words.
sync-device-add-online-help = Turn on sync there and sign in the same way.
sync-device-add-words-help = Turn on sync there and enter your sync words.
sync-add-passkey = Add a passkey
sync-add-passkey-help = It opens your data on a new device, so you don't have to type your sync words.
sync-add-passkey-action = Add

sync-words-recovery-help = You need them to add a device, or to get your synced data back.
sync-words-save = Save your sync words
sync-words-save-help = Write them down in this order. You need them to add a device, or to get your synced data back. Krypton can't show them again later.
sync-words-saved = I've saved them
sync-words-create = Get sync words
sync-words-create-help = Without them, you could lose your synced data when you lose your devices.
sync-words-new = Get new sync words
sync-words-new-help = Use this if you lost the old ones or someone else has seen them.
sync-words-new-action = Get new words
sync-words-new-question = Replace your sync words?
sync-words-new-question-help = The old words stop working once you've saved the new ones.

sync-problem-words-mistyped = These aren't sync words. Check them for typing mistakes.
sync-problem-words-wrong = These sync words don't belong to this data.
sync-problem-offline = Krypton can't reach the sync service. It tries again by itself when you're online.
sync-problem-sign-in-failed = You weren't signed in. Try again.
sync-problem-email-mistyped = That isn't an email address. Check it for typing mistakes.
sync-problem-email-expired = This link is too old or was used before. Ask for a new one.
sync-problem-too-many-tries = Too many tries. Wait a few minutes, then try again.
sync-problem-passkey-unusable = There is no passkey that can open your data. Choose another way.
sync-problem-not-approved = Your other device didn't allow this one.
