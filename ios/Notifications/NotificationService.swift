import UserNotifications

/// Opens a notification's sealed words with this phone's push key, so it says which agent and what
/// it waits for. If they won't open, the plain line Apple carried shows.
nonisolated final class NotificationService: UNNotificationServiceExtension {
    override func didReceive(
        _ request: UNNotificationRequest,
        withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
    ) {
        guard let content = request.content.mutableCopy() as? UNMutableNotificationContent else {
            contentHandler(request.content)
            return
        }
        if let sealed = content.userInfo["sealed"] as? String,
           let key = PushKey.read(),
           let alert = SealedAlert.open(sealed, key: key) {
            content.title = alert.title
            content.body = alert.body
            // An assistant's push sounds like it, unless its sounds are off; Focus and the silent
            // switch still decide whether any sound plays.
            if let sound = AssistantSounds.forNotification(pane: alert.pane, named: alert.sound, kept: AssistantSounds.read()) {
                content.sound = UNNotificationSound(named: UNNotificationSoundName(sound))
            }
        }
        contentHandler(content)
    }
}
