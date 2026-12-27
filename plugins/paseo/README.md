# whodo for Paseo

A cat in Paseo's sidebar. It lights up when an AI coding agent **outside** Paseo needs you: in Terminal,
iTerm2, Rex, Tern or tmux, or on one of your servers. Paseo's
notifications tell you too, also on your phone.

![A phone: 2 agents need you, Release notes for 2.4 and Nightly import, with a lit window and a cat](assets/phone.png)

## Install

You need [whodo](https://github.com/ahmetenesdur/whodo) 1.4.2 or later on the computer that runs Paseo (macOS or Linux), and Paseo 0.22.4
or later with plugins turned on:

```sh
brew install ahmetenesdur/tap/whodo
paseo plugin add git:ahmetenesdur/whodo:plugins/paseo
```

Paseo then asks once in each app, on the computer and on the phone, whether to allow the plugin.

What it shows, reads and sends is in the [overview](OVERVIEW.md).

## Development

```sh
npm ci && npm run typecheck && npm test
paseo plugin install "$PWD"
```
