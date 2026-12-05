// Made by scripts/make-theme.sh: the themes the settings offer, and smaltino's accents, each with a
// sample of its ground and accent in light and dark (null where it has no light). Not written by hand.

export interface Sample {
  ground: string;
  accent: string;
}

export interface OfferedTheme {
  /** As the account keeps it, and as data-palette on <html> (theme.css). */
  id: string;
  /** As its makers spell it: not translated. */
  name: string;
  /** Whether it comes in light: those that do not are dark only. */
  light: boolean;
  sample: { light: Sample | null; dark: Sample };
}

export interface Accent {
  /** As the account keeps it, and as data-accent on <html> (theme.css). */
  id: string;
  /** In English, for t(). */
  name: string;
  sample: { light: Sample; dark: Sample };
}

export const THEMES: OfferedTheme[] = [
  {
    "id": "smaltino",
    "name": "smaltino",
    "light": true,
    "sample": {
      "light": {
        "ground": "#f9f9f9",
        "accent": "#7e570f"
      },
      "dark": {
        "ground": "#131313",
        "accent": "#f3bd6e"
      }
    }
  },
  {
    "id": "solarized",
    "name": "Solarized",
    "light": true,
    "sample": {
      "light": {
        "ground": "#fdf6e3",
        "accent": "#005f96"
      },
      "dark": {
        "ground": "#002b36",
        "accent": "#58b0fa"
      }
    }
  },
  {
    "id": "gruvbox",
    "name": "Gruvbox",
    "light": true,
    "sample": {
      "light": {
        "ground": "#fbf1c7",
        "accent": "#9f3300"
      },
      "dark": {
        "ground": "#282828",
        "accent": "#ff9246"
      }
    }
  },
  {
    "id": "catppuccin",
    "name": "Catppuccin",
    "light": true,
    "sample": {
      "light": {
        "ground": "#eff1f5",
        "accent": "#761ddd"
      },
      "dark": {
        "ground": "#1e1e2e",
        "accent": "#cea9fa"
      }
    }
  },
  {
    "id": "nord",
    "name": "Nord",
    "light": false,
    "sample": {
      "light": null,
      "dark": {
        "ground": "#2e3440",
        "accent": "#9bd3e4"
      }
    }
  },
  {
    "id": "dracula",
    "name": "Dracula",
    "light": false,
    "sample": {
      "light": null,
      "dark": {
        "ground": "#282a36",
        "accent": "#cba6ff"
      }
    }
  },
  {
    "id": "one-dark",
    "name": "One Dark",
    "light": false,
    "sample": {
      "light": null,
      "dark": {
        "ground": "#282c34",
        "accent": "#8fc9ff"
      }
    }
  },
  {
    "id": "tokyo-night",
    "name": "Tokyo Night",
    "light": false,
    "sample": {
      "light": null,
      "dark": {
        "ground": "#1a1b26",
        "accent": "#7da5fa"
      }
    }
  }
];

export const ACCENTS: Accent[] = [
  {
    "id": "gold",
    "name": "Gold",
    "sample": {
      "light": {
        "ground": "#f9f9f9",
        "accent": "#7e570f"
      },
      "dark": {
        "ground": "#131313",
        "accent": "#f3bd6e"
      }
    }
  },
  {
    "id": "orange",
    "name": "Orange",
    "sample": {
      "light": {
        "ground": "#f9f9f9",
        "accent": "#8c4f26"
      },
      "dark": {
        "ground": "#131313",
        "accent": "#ffb68b"
      }
    }
  },
  {
    "id": "rose",
    "name": "Rose",
    "sample": {
      "light": {
        "ground": "#f9f9f9",
        "accent": "#8d4a5d"
      },
      "dark": {
        "ground": "#131313",
        "accent": "#ffb1c4"
      }
    }
  },
  {
    "id": "purple",
    "name": "Purple",
    "sample": {
      "light": {
        "ground": "#f9f9f9",
        "accent": "#6d538b"
      },
      "dark": {
        "ground": "#131313",
        "accent": "#d8bafa"
      }
    }
  },
  {
    "id": "blue",
    "name": "Blue",
    "sample": {
      "light": {
        "ground": "#f9f9f9",
        "accent": "#475d92"
      },
      "dark": {
        "ground": "#131313",
        "accent": "#b0c6ff"
      }
    }
  },
  {
    "id": "teal",
    "name": "Teal",
    "sample": {
      "light": {
        "ground": "#f9f9f9",
        "accent": "#006a6a"
      },
      "dark": {
        "ground": "#131313",
        "accent": "#80d5d4"
      }
    }
  },
  {
    "id": "green",
    "name": "Green",
    "sample": {
      "light": {
        "ground": "#f9f9f9",
        "accent": "#3b6939"
      },
      "dark": {
        "ground": "#131313",
        "accent": "#a1d39a"
      }
    }
  }
];
