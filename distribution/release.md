## Codex connection update

Alpha 3 retries a temporary Codex account check failure once before starting a model request. The retry applies only to a read-only status check. Clelie also gives more specific connection errors and keeps account details out of diagnostics. The standalone browser game is unchanged from Alpha 2.

## Bring your models into Aether Isles

In this preview, every selected model gets a turn in group chat. In Walk 3D, pick **Crew** to ask everyone who has joined. The crew takes turns presenting the shared answer. Open a name under the reply to read that character’s contribution, or choose one character for a direct chat.

* **Activity** shows input, output and cached tokens, context use and each model’s share. Switch between **Session** and **Request**.
* **Tasks** supports one-time and permanent work. Permanent tasks run when the queue clears and the worker is on.
* **Terminal** keeps provider-supplied thinking expanded in Trace. Press F4 for a larger view.

### Apple silicon Mac

Download **Clelie-macOS-arm64.zip** and extract the entire folder. For live chat, open Terminal in the extracted Clelie folder, run `./clelie`, select your providers and models, and open **F6 → Walk 3D → Meet your models**. Use your own provider accounts or a configured local model. Group prompts and relevant conversation history go to every participating provider and can consume paid quota.

**Start Clelie.command** opens the world with a simulated crew. Keep Terminal open while playing and press Control-C there to stop the host. The Mac preview lacks Apple Developer ID signing and notarization. macOS may block it.

Keep the host URL private. Use **Share** to invite guests on trusted Wi-Fi. Internet invitations are experimental. Guests cannot use your models or task board.

### Browser preview

[Play in your browser](https://ismail-mokoena.github.io/clelie-play/play.html) or save **Aether-Isles.html** for offline play. The browser preview uses simulated characters, needs no account and resets when you reload. WebGL 2 enables the 3D view.
