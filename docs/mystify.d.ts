// Official TypeScript definitions for yub4-tify extensions and scripted themes.
// Place `/// <reference path="./mystify.d.ts" />` at the top of your extension or theme script
// for full IDE autocomplete.
//
// Supported header metadata comments:
//   // @name        Display Name
//   // @description Short one-line summary
//   // @about       Longer paragraph shown on the detail page (repeatable)
//   // @version     1.0.0
//   // @author      Your Name
//   // @icon        layers | music | spark | heart | bookmark | ...
//   // @homepage    https://example.com
//   // @updateURL   https://raw.githubusercontent.com/user/repo/main/my-ext.js
//   // @permission  network, library, playlists
//   // @tags        utility, lyrics, visuals

declare namespace MystifyTypes {
    interface Track {
        uri: string;
        name: string;
        duration: number;
        explicit?: boolean;
        image?: string;
        color?: string | null;
        artists?: Array<{ name: string; uri: string }>;
        album?: { name: string; uri: string };
    }

    interface PlayerState {
        playing: boolean;
        loading: boolean;
        position: number;
        duration: number;
        serial: number;
        shuffle: boolean;
        repeat: 0 | 1 | 2;
        volume: number;
        liked: boolean;
        page: string;
        item: Track | null;
        context: { uri: string; name: string };
    }

    type SettingField =
        | { id?: string; type: "section"; label: string }
        | { id?: string; type: "info"; label: string; value?: string; description?: string }
        | { id: string; type: "toggle"; label: string; value?: boolean; description?: string; disabled?: boolean }
        | { id: string; type: "text" | "secret"; label: string; value?: string; placeholder?: string; description?: string; disabled?: boolean }
        | { id: string; type: "select"; label: string; value?: string; options: Array<{ value: string; label: string }>; description?: string; disabled?: boolean }
        | { id: string; type: "number" | "slider"; label: string; value?: number; min?: number; max?: number; step?: number; description?: string; disabled?: boolean }
        | { id: string; type: "color"; label: string; value?: string; description?: string; disabled?: boolean }
        | { id: string; type: "playlist"; label: string; value?: string; description?: string; disabled?: boolean }
        | { id: string; type: "button"; label: string; icon?: string; description?: string; disabled?: boolean };

    type PageBlock =
        | { type: "heading"; text: string }
        | { type: "text"; text: string; muted?: boolean }
        | { type: "stats"; items: Array<{ label: string; value: string; fraction?: number }> }
        | { type: "buttons"; items: Array<{ id: string; label: string; primary?: boolean }> }
        | { type: "cards"; items: Array<{ id: string; title: string; subtitle?: string; uri?: string; image?: string }> }
        | { type: "tracks"; items: Array<{ uri: string; title: string; artist?: string; duration_ms?: number }> };

    interface LyricsResult {
        /** LRC text with `[mm:ss.xx]` timestamps */
        synced?: string | null;
        /** Plain multi-line lyrics fallback */
        plain?: string | null;
    }

    interface LyricsProvider {
        name: string;
        fetch(track: { uri: string; title: string; artist: string; album: string; duration_ms: number }): Promise<LyricsResult | string | null> | LyricsResult | string | null;
    }
}

declare const Mystify: {
    readonly version: string;
    readonly name: string;

    playNext(tracks: string | string[]): Promise<void>;

    player: {
        play(): void;
        pause(): void;
        togglePlay(): void;
        next(): void;
        back(): void;
        seek(ms: number): void;
        setVolume(value: number): void;
        setCoverVideo(url: string | null): void;
        setCoverImage(url: string | null): void;
        clearCoverOverride(): void;
        setStatusBadge(text: string | null, color?: string | null): void;
        readonly data: MystifyTypes.PlayerState;
        addEventListener(event: "songchange" | "onplaypause" | "colorchange", cb: (data: any) => void): void;
        removeEventListener(event: "songchange" | "onplaypause" | "colorchange", cb: (data: any) => void): void;
    };

    lyrics: {
        registerProvider(provider: MystifyTypes.LyricsProvider): void;
    };

    pages: {
        register(opts: { id: string; title: string; icon?: string; onAction?: (actionId: string) => void }): void;
        update(id: string, blocks: MystifyTypes.PageBlock[]): void;
        open(id: string): void;
    };

    theme: {
        set(colors: Record<string, string>): void;
        reset(): void;
        mix(a: string, b: string, t: number): string;
        shade(color: string, lightness: number, saturation?: number): string;
        hsl(hue: number, saturation: number, lightness: number): string;
        contrast(a: string, b: string): number;
        readable(color: string, on: string, least?: number): string;
    };

    settings: {
        register(fields: MystifyTypes.SettingField[]): void;
        get<T = any>(id: string, fallback?: T): T;
        set(id: string, value: any): void;
        onChange(cb: (id: string, value: any, all: Record<string, any>) => void): () => void;
        onAction(cb: (id: string) => void): () => void;
    };

    ui: {
        showModal(opts: { title: string; text?: string; sections?: Array<{ heading?: string; text?: string; items?: string[] }>; buttons?: Array<{ id: string; label: string; primary?: boolean; danger?: boolean; disabled?: boolean }>; progress?: number }): void;
        closeModal(): void;
        openPage(id: string): void;
    };

    playlists: Record<string, any>;
    library: Record<string, any>;
    catalog: Record<string, any>;
};
