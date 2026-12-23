// Is there room for the wide page layouts? On a tablet that's the window's
// width; in the computer's main window it's the width of the library section.
import { createContext, useContext } from "react";
import { useMediaQuery } from "@mui/material";

/** The width of the section a page is in, when it isn't the whole window. */
export const PaneWidth = createContext<number | null>(null);

export function useWide(): boolean {
  const pane = useContext(PaneWidth);
  const window = useMediaQuery("(min-width: 900px)");
  return pane === null ? window : pane >= 680;
}
