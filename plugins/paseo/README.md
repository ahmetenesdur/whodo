# whodo for Paseo

**A light goes on when an agent needs you, also one outside Paseo.** One press opens [whodo](https://github.com/ahmetenesdur/whodo), and
you see who it is and what for: Claude Code, Codex, OpenCode and omp in Paseo, in any terminal and on your servers.

![Paseo with whodo open in it. The row in the sidebar has a lit window with a cat and says 1 needs you](assets/2.webp)

## Install

You need whodo 1.6.0 or later on the computer that runs Paseo (macOS or Linux), 1.11.0 for OpenCode in a terminal, and Paseo 0.22.4 or later with plugins
turned on:

```sh
brew install ahmetenesdur/tap/whodo
paseo plugin add git:ahmetenesdur/whodo:plugins/paseo
```

Paseo then asks once in each app, on the computer and on the phone, whether to allow the plugin.

**Notifications are on from the start,** for agents outside Paseo; Paseo tells you about its own. They come when a request still
waits for you after 30 seconds, not for one that was already older when the plugin started, and name the session and where it runs. In the plugin's settings you can leave the names out or turn them off.

What the light means, and what the plugin reads and sends, is in the [overview](OVERVIEW.md).

You can also use whodo in Paseo without the plugin: open a terminal and type `whodo`. The plugin adds the light and the notifications.

## Update and remove

Update: `brew upgrade whodo`, then `paseo plugin update whodo`. Quit whodo with `q` and open it again to see the new version.

Remove, with its settings: `paseo plugin remove whodo`

## Development

In this folder, with Node.js 24:

```sh
npm ci && npm run typecheck && npm test
paseo plugin install "$PWD"
```
