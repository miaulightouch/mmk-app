<script setup lang="ts">
// The UI's icons, all SVG. `label` names it for screen readers; without one it is decoration.
const props = defineProps<{ name: GlyphName; size?: number; label?: string }>()
// In rem: the icons scale with the page zoom (lib/zoom.ts), as the text beside them does.
const rem = `${(props.size ?? 16) / 16}rem`
</script>

<script lang="ts">
export type GlyphName =
  | 'meter'
  | 'analysis'
  | 'hide'
  | 'settings'
  | 'qr'
  | 'close'
  | 'star'
  | 'pet'
  | 'companion'
  | 'chevron'
  | 'check'
  | 'trash'
  | 'download'
  | 'play'
  | 'pause'
  | 'stop'
  | 'list'
  | 'file'
  | 'tasks'
  | 'puzzle'
  | 'grip'
  | 'search'
  | 'pin'
  | 'shop'
  | 'plus'
  | 'minus'
  | 'zoom'
  | 'chat'
  | 'globe'
  | 'hammer'
  | 'person'
  | 'bell'
  | 'window'
  | 'desktop'
  | 'phone'
  | 'bag'
type Part =
  | { d: string; stroke?: number; opacity?: number }
  | { ellipse: [number, number, number, number] }
  | { circle: [number, number, number]; opacity?: number }

/** 24 × 24 shapes; a `stroke` width makes a path an outline. */
const ICONS = {
  meter: [{ d: 'M5 20v-8M10 20V7M15 20v-9M20 20V4', stroke: 2.6 }],
  analysis: [
    { d: 'M4 4v16h16', stroke: 2 },
    { d: 'M4 19l5-6 4 3 7-9', stroke: 2.2 },
  ],
  hide: [{ d: 'M4 4h16v16H4ZM9 4v16M16 9.5 13.5 12l2.5 2.5', stroke: 2 }],
  settings: [
    {
      d: 'M18.4 13a7.5 7.5 0 0 0 0-2l2-1.6-2-3.4-2.4 1a7.3 7.3 0 0 0-1.7-1L14 3.5h-4l-.4 2.5a7.3 7.3 0 0 0-1.7 1l-2.4-1-2 3.4 2 1.6a7.5 7.5 0 0 0 0 2l-2 1.6 2 3.4 2.4-1c.5.4 1.1.7 1.7 1l.4 2.5h4l.4-2.5c.6-.3 1.2-.6 1.7-1l2.4 1 2-3.4-2-1.6ZM12 15.5a3.5 3.5 0 1 1 0-7 3.5 3.5 0 0 1 0 7Z',
    },
  ],
  qr: [
    {
      d: 'M3 3h8v8H3V3Zm2 2v4h4V5H5Zm8-2h8v8h-8V3Zm2 2v4h4V5h-4ZM3 13h8v8H3v-8Zm2 2v4h4v-4H5Zm8-2h2v2h-2v-2Zm2 2h2v2h-2v-2Zm2-2h2v2h-2v-2Zm2 2h2v2h-2v-2Zm-6 2h2v2h-2v-2Zm2 2h2v2h-2v-2Zm2-2h2v2h-2v-2Zm2 2h2v2h-2v-2Z',
    },
  ],
  close: [{ d: 'M6 6l12 12M18 6L6 18', stroke: 2.5 }],
  chevron: [{ d: 'M6 9l6 6 6-6', stroke: 2.5 }],
  check: [{ d: 'M5 12.5l4.5 4.5L19 7.5', stroke: 2.5 }],
  trash: [{ d: 'M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3', stroke: 2 }],
  download: [{ d: 'M12 4v11M7 10l5 5 5-5M5 20h14', stroke: 2 }],
  play: [{ d: 'M7 4.5v15L19.5 12Z' }],
  pause: [{ d: 'M6.5 5h4v14h-4ZM13.5 5h4v14h-4Z' }],
  stop: [{ d: 'M6 6h12v12H6Z' }],
  list: [{ d: 'M9 6h11M9 12h11M9 18h11M4.5 6h.01M4.5 12h.01M4.5 18h.01', stroke: 2 }],
  tasks: [{ d: 'M4 6.5l1.8 1.8L9 5M4 12.5l1.8 1.8L9 11M4 18.5l1.8 1.8L9 17M12 7h8M12 13h8M12 19h8', stroke: 2 }],
  bag: [
    {
      d: 'M7 8h10a2 2 0 0 1 2 2v9a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1v-9a2 2 0 0 1 2-2ZM9 8V6.5a3 3 0 0 1 6 0V8M5 14h14',
      stroke: 2,
    },
  ],
  grip: [{ d: 'M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01', stroke: 3.2 }],
  puzzle: [{ d: 'M10 6a2 2 0 1 1 4 0h5v5a2 2 0 1 1 0 4v5H5v-5a2 2 0 1 0 0-4V6Z', stroke: 2 }],
  file: [{ d: 'M6 3h8l4 4v14H6ZM14 3v4h4M9 12h6M9 16h6', stroke: 2 }],
  star: [{ d: 'M12 2.8l2.8 5.8 6.3.8-4.6 4.4 1.2 6.3L12 17l-5.7 3.1 1.2-6.3-4.6-4.4 6.3-.8Z' }],
  pet: [
    { ellipse: [5, 10.5, 2.2, 2.8] },
    { ellipse: [9.3, 5.5, 2.3, 3] },
    { ellipse: [14.7, 5.5, 2.3, 3] },
    { ellipse: [19, 10.5, 2.2, 2.8] },
    {
      d: 'M12 11c-3 0-6.5 4.3-6.5 7.2C5.5 20.4 7.3 21 9 21c1.2 0 2-.6 3-.6s1.8.6 3 .6c1.7 0 3.5-.6 3.5-2.8C18.5 15.3 15 11 12 11Z',
    },
  ],
  companion: [
    { circle: [8.5, 7.5, 3.5] },
    { d: 'M1.5 20c0-4 3-6.5 7-6.5s7 2.5 7 6.5Z' },
    { circle: [17, 8.5, 3], opacity: 0.7 },
    { d: 'M16.6 13.6c3.6.2 5.9 2.6 5.9 6.4h-5.2c0-2.6-.9-4.8-2.6-6.1.6-.2 1.2-.3 1.9-.3Z', opacity: 0.7 },
  ],
  search: [{ circle: [10.5, 10.5, 6.2] }, { d: 'M15.5 15.5 20 20', stroke: 2.4 }],
  pin: [
    {
      d: 'M12 21s-6.5-5.9-6.5-11a6.5 6.5 0 0 1 13 0c0 5.1-6.5 11-6.5 11Z M12 12.4a2.4 2.4 0 1 0 0-4.8 2.4 2.4 0 0 0 0 4.8Z',
      stroke: 2,
    },
  ],
  shop: [
    {
      d: 'M4 9.5 5.5 4h13L20 9.5M4 9.5a2.7 2.7 0 0 0 5.3 0 2.7 2.7 0 0 0 5.4 0 2.7 2.7 0 0 0 5.3 0M5.5 12.5V20h13v-7.5M10 20v-4.5h4V20',
      stroke: 1.9,
    },
  ],
  plus: [{ d: 'M12 5v14M5 12h14', stroke: 2.5 }],
  minus: [{ d: 'M5 12h14', stroke: 2.5 }],
  zoom: [{ d: 'M10.5 4.5a6 6 0 1 0 0 12 6 6 0 1 0 0-12ZM15 15l5 5M8 10.5h5M10.5 8v5', stroke: 2 }],
  chat: [{ d: 'M4 5h16v11H11l-4.5 4v-4H4Z', stroke: 1.9 }],
  globe: [
    {
      d: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18ZM3 12h18M12 3c2.5 2.5 3.5 5.5 3.5 9s-1 6.5-3.5 9c-2.5-2.5-3.5-5.5-3.5-9S9.5 5.5 12 3Z',
      stroke: 1.8,
    },
  ],
  hammer: [
    { d: 'M13 4.5h5l2 2-2 2-1.5-1.5-6 6M9.5 9.5l-5.6 5.6a2 2 0 0 0 2.8 2.8l5.6-5.6M11 4.5l5.5 5.5', stroke: 1.9 },
  ],
  person: [{ circle: [12, 8, 3.6] }, { d: 'M4.5 20c.8-4 3.8-6 7.5-6s6.7 2 7.5 6', stroke: 1.9 }],
  bell: [{ d: 'M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 2h-15ZM10 21a2.2 2.2 0 0 0 4 0', stroke: 1.9 }],
  window: [{ d: 'M4 5h16v14H4ZM4 9.5h16M7 7.2h.01', stroke: 1.9 }],
  desktop: [{ d: 'M3 5h18v11H3ZM9 20h6M12 16v4', stroke: 1.9 }],
  phone: [{ d: 'M8 3h8a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H8a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1ZM11 18h2', stroke: 1.9 }],
} satisfies Record<GlyphName, Part[]>
</script>

<template>
  <svg
    class="shrink-0"
    :style="{ width: rem, height: rem, minWidth: rem }"
    viewBox="0 0 24 24"
    :width="props.size ?? 16"
    :height="props.size ?? 16"
    :role="props.label ? 'img' : undefined"
    :aria-label="props.label"
    :aria-hidden="props.label ? undefined : 'true'"
  >
    <title v-if="props.label">{{ props.label }}</title>
    <template v-for="(p, i) in ICONS[props.name] as Part[]" :key="i">
      <ellipse
        v-if="'ellipse' in p"
        :cx="p.ellipse[0]"
        :cy="p.ellipse[1]"
        :rx="p.ellipse[2]"
        :ry="p.ellipse[3]"
        fill="currentColor"
      />
      <circle
        v-else-if="'circle' in p"
        :cx="p.circle[0]"
        :cy="p.circle[1]"
        :r="p.circle[2]"
        :opacity="p.opacity"
        fill="currentColor"
      />
      <path
        v-else-if="p.stroke"
        :d="p.d"
        fill="none"
        stroke="currentColor"
        :stroke-width="p.stroke"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
      <path v-else :d="p.d" :opacity="p.opacity" fill="currentColor" />
    </template>
  </svg>
</template>
