/** Starter content for "New project" (blank and example), seeded through the files API. */

export interface ProjectTemplate {
	id: 'blank' | 'example';
	label: string;
	description: string;
	files: Record<string, string>;
}

const BLANK = String.raw`\documentclass[11pt]{article}
\usepackage{fontspec}
\usepackage{amsmath}
\usepackage{hyperref}

\title{Untitled}
\author{}
\date{\today}

\begin{document}
\maketitle

\section{Introduction}
Start writing here.

\end{document}
`;

const EXAMPLE_MAIN = String.raw`\documentclass[11pt]{article}
\usepackage{fontspec}
\usepackage{amsmath, amssymb}
\usepackage{graphicx}
\usepackage{booktabs}
\usepackage[margin=2.5cm]{geometry}
\usepackage{hyperref}

\title{A Short Tour of ThoTeX}
\author{Your Name}
\date{\today}

\begin{document}
\maketitle

\begin{abstract}
This example shows the building blocks of a LaTeX document: sections,
mathematics, lists, tables and cross references. Edit anything and press
\textbf{Recompile} (Ctrl+Enter) to see the PDF update.
\end{abstract}

\section{Introduction}\label{sec:intro}
ThoTeX compiles with \emph{XeLaTeX}, so Unicode text works out of the box:
naïve café, Ελληνικά, and Bahasa Indonesia.

\section{Mathematics}\label{sec:math}
Inline math sits in the text, like $e^{i\pi} + 1 = 0$. Displayed equations
are numbered and can be referenced:
\begin{equation}\label{eq:gauss}
  \int_{-\infty}^{\infty} e^{-x^2}\,dx = \sqrt{\pi}.
\end{equation}
Equation~\eqref{eq:gauss} is the Gaussian integral.

\section{Lists and tables}
\begin{itemize}
  \item Use the toolbar to insert figures, tables and lists.
  \item Open the \textbf{File outline} to jump between sections.
\end{itemize}

\begin{table}[htbp]
  \centering
  \begin{tabular}{lrr}
    \toprule
    Engine  & Unicode & System fonts \\
    \midrule
    pdfLaTeX & partial & no  \\
    XeLaTeX  & yes     & yes \\
    \bottomrule
  \end{tabular}
  \caption{Why XeLaTeX.}
  \label{tab:engines}
\end{table}

\section{Conclusion}
See Section~\ref{sec:intro} and Table~\ref{tab:engines}. Happy writing!

\end{document}
`;

export const TEMPLATES: ProjectTemplate[] = [
	{ id: 'blank', label: 'Blank project', description: 'An empty article with a title', files: { 'main.tex': BLANK } },
	{
		id: 'example',
		label: 'Example project',
		description: 'A short tour: math, tables, cross references',
		files: { 'main.tex': EXAMPLE_MAIN }
	}
];
