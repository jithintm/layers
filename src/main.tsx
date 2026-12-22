import { createRoot } from "react-dom/client";
import "@fontsource-variable/inter";
import "@/registry/foundation.css";
import "./app.css";
import App from "./App";

const dark = window.matchMedia("(prefers-color-scheme: dark)");
const theme = () => (document.documentElement.dataset.theme = dark.matches ? "dark" : "light");
dark.addEventListener("change", theme);
theme();

createRoot(document.getElementById("root")!).render(<App />);
