/**
 * Editor colour themes. "ThoTeX" follows the app's palette (light or dark);
 * the others are fixed palettes of well-known editor themes. The editor reads
 * these as CSS variables (--ed-*), falling back to the app's colours.
 */

export interface EditorPalette {
	bg: string;
	fg: string;
	gutterFg: string;
	border: string;
	activeLine: string;
	selection: string;
	cursor: string;
	keyword: string;
	tag: string;
	comment: string;
	string: string;
	number: string;
	bracket: string;
	operator: string;
	variable: string;
	heading: string;
	invalid: string;
}

export interface EditorTheme {
	id: string;
	label: string;
	dark: boolean;
	/** null: follow the app's theme. */
	palette: EditorPalette | null;
}

export const EDITOR_THEMES: EditorTheme[] = [
	{ id: 'thotex', label: 'ThoTeX', dark: false, palette: null },
	{
		id: 'github-light',
		label: 'GitHub Light',
		dark: false,
		palette: {
			bg: '#ffffff', fg: '#1f2328', gutterFg: '#8c959f', border: '#d0d7de', activeLine: '#f6f8fa', selection: '#b6e3ff', cursor: '#0969da',
			keyword: '#cf222e', tag: '#8250df', comment: '#6e7781', string: '#0a3069', number: '#0550ae', bracket: '#57606a',
			operator: '#0550ae', variable: '#953800', heading: '#1f2328', invalid: '#82071e'
		}
	},
	{
		id: 'solarized-light',
		label: 'Solarized Light',
		dark: false,
		palette: {
			bg: '#fdf6e3', fg: '#586e75', gutterFg: '#93a1a1', border: '#eee8d5', activeLine: '#eee8d5', selection: '#e4dcc2', cursor: '#586e75',
			keyword: '#859900', tag: '#268bd2', comment: '#93a1a1', string: '#2aa198', number: '#d33682', bracket: '#657b83',
			operator: '#cb4b16', variable: '#b58900', heading: '#073642', invalid: '#dc322f'
		}
	},
	{
		id: 'github-dark',
		label: 'GitHub Dark',
		dark: true,
		palette: {
			bg: '#0d1117', fg: '#e6edf3', gutterFg: '#6e7681', border: '#30363d', activeLine: '#161b22', selection: '#264f78', cursor: '#2f81f7',
			keyword: '#ff7b72', tag: '#d2a8ff', comment: '#8b949e', string: '#a5d6ff', number: '#79c0ff', bracket: '#c9d1d9',
			operator: '#79c0ff', variable: '#ffa657', heading: '#e6edf3', invalid: '#f85149'
		}
	},
	{
		id: 'one-dark',
		label: 'One Dark',
		dark: true,
		palette: {
			bg: '#282c34', fg: '#abb2bf', gutterFg: '#636d83', border: '#181a1f', activeLine: '#2c313c', selection: '#3e4451', cursor: '#528bff',
			keyword: '#c678dd', tag: '#e06c75', comment: '#7f848e', string: '#98c379', number: '#d19a66', bracket: '#abb2bf',
			operator: '#56b6c2', variable: '#e5c07b', heading: '#e06c75', invalid: '#ff6b6b'
		}
	},
	{
		id: 'dracula',
		label: 'Dracula',
		dark: true,
		palette: {
			bg: '#282a36', fg: '#f8f8f2', gutterFg: '#6272a4', border: '#21222c', activeLine: '#343746', selection: '#44475a', cursor: '#f8f8f0',
			keyword: '#ff79c6', tag: '#8be9fd', comment: '#6272a4', string: '#f1fa8c', number: '#bd93f9', bracket: '#f8f8f2',
			operator: '#ff79c6', variable: '#50fa7b', heading: '#bd93f9', invalid: '#ff5555'
		}
	},
	{
		id: 'monokai',
		label: 'Monokai',
		dark: true,
		palette: {
			bg: '#272822', fg: '#f8f8f2', gutterFg: '#75715e', border: '#3e3d32', activeLine: '#3e3d32', selection: '#49483e', cursor: '#f8f8f0',
			keyword: '#f92672', tag: '#66d9ef', comment: '#75715e', string: '#e6db74', number: '#ae81ff', bracket: '#f8f8f2',
			operator: '#f92672', variable: '#a6e22e', heading: '#fd971f', invalid: '#f44747'
		}
	},
	{
		id: 'nord',
		label: 'Nord',
		dark: true,
		palette: {
			bg: '#2e3440', fg: '#d8dee9', gutterFg: '#4c566a', border: '#3b4252', activeLine: '#3b4252', selection: '#434c5e', cursor: '#d8dee9',
			keyword: '#81a1c1', tag: '#88c0d0', comment: '#616e88', string: '#a3be8c', number: '#b48ead', bracket: '#eceff4',
			operator: '#81a1c1', variable: '#d08770', heading: '#8fbcbb', invalid: '#bf616a'
		}
	},
	{
		id: 'solarized-dark',
		label: 'Solarized Dark',
		dark: true,
		palette: {
			bg: '#002b36', fg: '#839496', gutterFg: '#586e75', border: '#073642', activeLine: '#073642', selection: '#274642', cursor: '#93a1a1',
			keyword: '#859900', tag: '#268bd2', comment: '#586e75', string: '#2aa198', number: '#d33682', bracket: '#839496',
			operator: '#cb4b16', variable: '#b58900', heading: '#93a1a1', invalid: '#dc322f'
		}
	}
];

export function editorTheme(id: string): EditorTheme {
	return EDITOR_THEMES.find((t) => t.id === id) ?? EDITOR_THEMES[0];
}

/** The theme as CSS variables for the editor root (empty for "ThoTeX"). */
export function editorThemeVars(id: string): Record<string, string> {
	const p = editorTheme(id).palette;
	if (!p) return {};
	const out: Record<string, string> = {};
	for (const [k, v] of Object.entries(p)) out[`--ed-${k.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`)}`] = v;
	return out;
}
