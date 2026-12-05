// JSX for the design kit, on React's createElement: the page that runs the kit gives it
// React 18 as a plain script (window.React), which has no jsx-runtime of its own.
import { createElement, Fragment, type ElementType } from "react";

export { Fragment };

export function jsx(type: ElementType, props: Record<string, unknown>, key?: string | number): unknown {
  return createElement(type, key === undefined ? props : { ...props, key });
}

export { jsx as jsxs, jsx as jsxDEV };
