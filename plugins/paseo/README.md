# whodo for Paseo

**Who's doing what? Your AI coding agents on one screen, also on your phone.** It shows what each one does, who has finished, who needs you
and what keeps the computer busy, for the agents in Paseo and for those in Terminal, iTerm2, Rex, Tern or tmux, on this computer and on your
servers. An agent in Paseo opens with a tap, if this app is connected to its Paseo.

![A phone: 1 agent needs you, Release notes for 2.4. Two have finished, four are at work, each with what it is doing](assets/phone.png)

A row in the sidebar says what matters most, with up to six small windows, one for each agent. The one that needs you is lit.

## Install

You need [whodo](https://github.com/ahmetenesdur/whodo) 1.5.0 or later on the computer that runs Paseo (macOS or Linux), and Paseo 0.22.4
or later with plugins turned on:

```sh
brew install ahmetenesdur/tap/whodo
paseo plugin add git:ahmetenesdur/whodo:plugins/paseo
```

Paseo then asks once in each app, on the computer and on the phone, whether to allow the plugin.

**Notifications are on from the start,** for agents outside Paseo; Paseo tells you about its own. They come when a new request still
waits for you after 30 seconds, and name the session and where it runs. Everybody who has access to this Paseo may see them. In the
plugin's settings you can leave the names out or turn them off. The plugin does not notify you when an agent finishes; that is on the screen.

What it shows, reads and sends is in the [overview](OVERVIEW.md).

## Update and remove

Update: `brew upgrade whodo`, then `paseo plugin update whodo`. With an older whodo the plugin shows only who needs you and how many are at
work.

Remove, with its settings: `paseo plugin remove whodo`

## Development

In this folder, with Node.js 24:

```sh
npm ci && npm run typecheck && npm test
paseo plugin install "$PWD"
```
