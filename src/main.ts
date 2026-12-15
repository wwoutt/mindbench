// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
import { createApp, defineAsyncComponent } from "vue";
import "./style.css";

/** The phone app (Android) has its own screens: Lumo Code doesn't run on a phone.
 *  `?mobile` shows them in a browser too, for development. */
const mobile = /Android/i.test(navigator.userAgent) || new URLSearchParams(location.search).has("mobile");

createApp(defineAsyncComponent(() => (mobile ? import("./MobileApp.vue") : import("./App.vue")))).mount("#app");
