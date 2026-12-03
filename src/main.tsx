// The main window.

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { api, toAppError } from "./api";
import App from "./App";
import { boot, tameContextMenu } from "./app/boot";
import "./styles.css";

tameContextMenu();

const root = document.getElementById("root");
if (root) {
  const view = createRoot(root);
  Promise.all([boot(), api.updateStatus()])
    .then(([started, update]) => {
      view.render(
        <StrictMode>
          <App boot={{ ...started, update }} />
        </StrictMode>,
      );
    })
    .catch((error: unknown) => {
      const failure = toAppError(error);
      view.render(<div className="boot-error">{failure.params?.message ?? failure.code}</div>);
    });
}
