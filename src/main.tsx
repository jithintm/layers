import { createRoot } from "react-dom/client";
import "@fontsource-variable/inter";
import "@/registry/foundation.css";
import "./app.css";
import App from "./App";
import { applyLook } from "./look";

applyLook();

createRoot(document.getElementById("root")!).render(<App />);
