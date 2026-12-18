export type Lang = "en" | "sl";

export const strings = {
  en: {
    appName: "Shot2Doc",
    stepAdd: "Add",
    stepCheck: "Check",
    stepSave: "Save",
    darkTheme: "Dark theme",
    lightTheme: "Light theme",
    settings: "Settings",
    heroTitle: "Turn screenshots into a Word file",
    heroHint: "Drop your screenshots anywhere here, or press the button to choose them.",
    addScreenshots: "Add screenshots",
    privacyNote: "Your files stay on this computer.",
    addedHeading: (n: number) => `${n} screenshot${n === 1 ? "" : "s"} added`,
    dragOrderHint: "Is the order right? Drag a screenshot to move it.",
    undo: "Undo",
    redo: "Redo",
    addMore: "Add more",
    newProject: "Start new",
    readingProgress: (cur: number, tot: number) => `Reading screenshot ${cur} of ${tot}`,
    stopReading: "Stop",
    autoOrderedBanner: "Put in order by matching the text between screenshots.",
    suggestedOrderBanner: "A better order was found by matching the text between screenshots.",
    applySuggestedOrder: "Use suggested order",
    duplicateRemove: (n: number) => `Remove ${n}`,
    keepBoth: "Keep both",
    statusReady: "Ready",
    statusReading: "Reading",
    statusSelected: "Selected",
    statusDone: "Done",
    statusFailed: "Not opened",
    crop: "Crop",
    remove: "Remove",
    continueArrow: "Continue →",
    readingWaitHint: "Reading your screenshots… You can drag to reorder or crop while it finishes.",
    readyFooterHint: "Put in order by matching the text between screenshots.",
    // Crop modal
    cropTitle: (n: number) => `Crop screenshot ${n}`,
    cropHint: "Drag the edges of the green frame to keep only the document text.",
    resetCrop: "Reset",
    useForAllSameSize: "Use for all screenshots of the same size",
    cancel: "Cancel",
    saveCrop: "Save crop",
    // Check screen
    headingTool: "Heading",
    listTool: "List",
    boldTool: "Bold",
    highlightTool: "Highlight",
    splitBlock: "Split",
    mergeBlock: "Merge",
    moveUp: "Move up",
    moveDown: "Move down",
    deleteBlock: "Delete",
    cropPicture: "Crop picture",
    problemsLeft: (left: number, total: number) =>
      total === 0 ? "No problems left" : `${left} of ${total} problems left`,
    noProblemsTitle: "Everything looks good",
    noProblemsBody: "Click anywhere in the document on the left to edit text, or continue to save your Word file.",
    badgeUnsure: "? Unsure",
    badgeCutOff: "✂ Cut off",
    badgePossibleGap: "⇄ Possible gap",
    badgeCheckLayout: "☷ Check layout",
    unsurePrompt: (w: string) => `“${w}” may be wrong. What does the picture say?`,
    cutOffPrompt: "Part of this line is cut off or covered. What should it say?",
    gapPrompt: "Screenshots do not overlap cleanly here. Check if a line is missing.",
    layoutPrompt: "Check the look or structure of this part.",
    keepWord: (w: string) => (w ? `Keep “${w}”` : "Keep as is"),
    keepEverywhere: "Keep everywhere in this document",
    alwaysAccept: "Always accept this word",
    orTypeYourself: "Or type it yourself",
    applyText: "Use this text",
    addMissingScreenshot: "Add missing screenshot",
    nothingMissing: "Nothing is missing",
    undoJoin: "Undo join (keep both copies)",
    makeHeading: "Make heading",
    makeListItem: "Make list item",
    editCropBtn: "Adjust crop",
    nextProblem: "Next problem →",
    previous: "← Previous",
    skipTheRest: "Skip the rest",
    whereItCameFrom: (n: number | null) =>
      n ? `Where it came from: screenshot ${n}` : "Where it came from",
    clickToEnlarge: "Click to enlarge",
    lightboxWideTitle: (n: number) => `Line in context — screenshot ${n}`,
    lightboxFullTitle: (n: number) => `Screenshot ${n}`,
    showFullScreenshot: "Full screenshot",
    showLineWidth: "Line width",
    cropRegionLegend: "Area shown above",
    selectBlockHint: "Click any line or picture on the page to edit it directly.",
    // Picture crop modal
    picCropTitle: "Adjust picture crop",
    picCropHint: "Drag the frame so it includes the whole diagram and all its labels.",
    // Save screen
    lookWholeDoc: "← Look at the whole document",
    docReadyTitle: "Your document is ready",
    screenshotsUsed: "Screenshots used",
    headingsFound: "Headings found",
    picturesFound: "Pictures",
    problemsStillMarked: (n: number) =>
      `${n} problem${n === 1 ? " is" : "s are"} still marked`,
    goBackAndCheck: "Go back and check",
    fileNameLabel: "File name",
    saveInPrefix: "Save in:",
    savedInPrefix: "Saved in",
    changeFolder: "Change folder",
    saveAsWord: "Save as Word ↓",
    saving: "Saving…",
    savedSuccessBtn: "Saved!",
    savedBannerTitle: (name: string) => `Saved ${name}`,
    saveErrorPrefix: "Could not save file:",
    copyErrorShort: "Copy error",
    errorCrashTitle: "Shot2Doc stopped unexpectedly last time",
    errorRuntimeTitle: "Something went wrong",
    errorAutosaveNote: "Your work is saved automatically. You can copy the details below to inspect or share what happened.",
    copyErrorDetails: "Copy error details",
    errorCopied: "Copied!",
    errorDismiss: "Dismiss",
    errorReloadApp: "Reload app",
    openFile: "Open Word file",
    showInFolder: "Show in folder",
    // Settings modal
    settingsTitle: "Settings",
    close: "Close",
    themeSection: "Theme",
    followWindowsTheme: "Follow the Windows theme",
    themeLight: "Light",
    themeDark: "Dark",
    languageSection: "Language",
    followWindowsLang: "Follow Windows",
    ocrSection: "Text reading & letters",
    restrictCharsetLabel: "Allow only Slovenian and standard Latin letters",
    allowedCharsLabel: "Allowed characters",
    resetChars: "Default letters",
    wordExportSection: "Word file format",
    keepArrowBulletsLabel: "Keep arrow bullets (→) instead of standard dots (•)",
    keepColorsLabel: "Keep original text colors (darkened on white paper)",
    directMlLabel: "Use graphics card when available (DirectML, optional)",
    customDictSection: "Always accepted words",
    customDictEmpty: "No custom words saved yet.",
    aboutSection: "Privacy & licenses",
    versionLabel: (v: string) => `Version ${v}`,
    aboutText: "100% offline. Uses PP-OCRv6 (Apache-2.0), ONNX Runtime (MIT), and Slovenian LibreOffice dictionary (GPL/LGPL). Your screenshots never leave this computer.",
    diagnosticsSection: "Troubleshooting & logs",
    copyDiagnosticsBtn: "Copy diagnostic info",
    diagnosticsCopied: "Copied diagnostics!",
    openLogsFolderBtn: "Open logs folder",
  },
  sl: {
    appName: "Shot2Doc",
    stepAdd: "Dodaj",
    stepCheck: "Preveri",
    stepSave: "Shrani",
    darkTheme: "Temna tema",
    lightTheme: "Svetla tema",
    settings: "Nastavitve",
    heroTitle: "Pretvori posnetke zaslona v Wordov dokument",
    heroHint: "Povlecite posnetke zaslona sem ali pritisnite gumb za izbiro.",
    addScreenshots: "Dodaj posnetke",
    privacyNote: "Vaše datoteke ostanejo v tem računalniku.",
    addedHeading: (n: number) =>
      n === 1
        ? "1 dodan posnetek"
        : n === 2
          ? "2 dodana posnetka"
          : n === 3 || n === 4
            ? `${n} dodani posnetki`
            : `${n} dodanih posnetkov`,
    dragOrderHint: "Je vrstni red pravi? Povlecite posnetek, da ga premaknete.",
    undo: "Razveljavi",
    redo: "Uveljavi",
    addMore: "Dodaj več",
    newProject: "Nov dokument",
    readingProgress: (cur: number, tot: number) => `Branje posnetka ${cur} od ${tot}`,
    stopReading: "Ustavi",
    autoOrderedBanner: "Razvrščeno samodejno glede na ujemajoče se besedilo.",
    suggestedOrderBanner: "Najden je boljši vrstni red glede na prekrivanje besedila.",
    applySuggestedOrder: "Uporabi predlagani vrstni red",
    duplicateRemove: (n: number) => `Odstrani ${n}`,
    keepBoth: "Obdrži oba",
    statusReady: "Pripravljeno",
    statusReading: "Berem",
    statusSelected: "Izbrano",
    statusDone: "Končano",
    statusFailed: "Ni odprto",
    crop: "Obreži",
    remove: "Odstrani",
    continueArrow: "Nadaljuj →",
    readingWaitHint: "Branje posnetkov … Vrstni red in obrezovanje lahko urejate že med branjem.",
    readyFooterHint: "Razvrščeno glede na prekrivanje besedila med posnetki.",
    cropTitle: (n: number) => `Obreži posnetek ${n}`,
    cropHint: "Povlecite robove zelenega okvirja, da ostane le besedilo dokumenta.",
    resetCrop: "Ponastavi",
    useForAllSameSize: "Uporabi za vse posnetke enake velikosti",
    cancel: "Prekliči",
    saveCrop: "Shrani obrez",
    headingTool: "Naslov",
    listTool: "Seznam",
    boldTool: "Krepko",
    highlightTool: "Označi",
    splitBlock: "Razdeli",
    mergeBlock: "Združi",
    moveUp: "Premakni gor",
    moveDown: "Premakni dol",
    deleteBlock: "Izbriši",
    cropPicture: "Obreži sliko",
    problemsLeft: (left: number, total: number) =>
      total === 0 ? "Brez označenih težav" : `${left} od ${total} težav ostaja`,
    noProblemsTitle: "Vse je videti v redu",
    noProblemsBody: "Kliknite kamorkoli v dokument na levi za urejanje ali nadaljujte na shranjevanje.",
    badgeUnsure: "? Negotovo",
    badgeCutOff: "✂ Odrezano",
    badgePossibleGap: "⇄ Možna vrzel",
    badgeCheckLayout: "☷ Preveri obliko",
    unsurePrompt: (w: string) => `Beseda »${w}« je morda napačna. Kaj piše na sliki?`,
    cutOffPrompt: "Del te vrstice je odrezan ali zakrit. Kaj naj piše?",
    gapPrompt: "Posnetka se tukaj ne prekrivata jasno. Preverite, ali kaj manjka.",
    layoutPrompt: "Preverite obliko ali videz tega dela.",
    keepWord: (w: string) => (w ? `Obdrži »${w}«` : "Obdrži kot je"),
    keepEverywhere: "Obdrži povsod v tem dokumentu",
    alwaysAccept: "Vedno sprejmi to besedo",
    orTypeYourself: "Ali vpišite sami",
    applyText: "Uporabi besedilo",
    addMissingScreenshot: "Dodaj manjkajoči posnetek",
    nothingMissing: "Nič ne manjka",
    undoJoin: "Razveljavi združitev (obdrži oba)",
    makeHeading: "Pretvori v naslov",
    makeListItem: "Pretvori v alinejo",
    editCropBtn: "Prilagodi obrez",
    nextProblem: "Naslednja težava →",
    previous: "← Prejšnja",
    skipTheRest: "Preskoči ostale",
    whereItCameFrom: (n: number | null) =>
      n ? `Od kod je prišlo: posnetek ${n}` : "Od kod je prišlo",
    clickToEnlarge: "Kliknite za povečavo",
    lightboxWideTitle: (n: number) => `Vrstica v širini — posnetek ${n}`,
    lightboxFullTitle: (n: number) => `Posnetek ${n}`,
    showFullScreenshot: "Celoten posnetek",
    showLineWidth: "Širina vrstice",
    cropRegionLegend: "Območje zgornjega izreza",
    selectBlockHint: "Kliknite katerokoli vrstico ali sliko v dokumentu za urejanje.",
    picCropTitle: "Prilagodi obrez slike",
    picCropHint: "Povlecite okvir tako, da zajame celotno sliko in vse napise.",
    lookWholeDoc: "← Poglej celoten dokument",
    docReadyTitle: "Dokument je pripravljen",
    screenshotsUsed: "Uporabljeni posnetki",
    headingsFound: "Najdeni naslovi",
    picturesFound: "Slike",
    problemsStillMarked: (n: number) =>
      n === 1 ? "1 težava je še označena" : `${n} težav je še označenih`,
    goBackAndCheck: "Pojdi nazaj in preveri",
    fileNameLabel: "Ime datoteke",
    saveInPrefix: "Shrani v:",
    savedInPrefix: "Shranjeno v",
    changeFolder: "Spremeni mapo",
    saveAsWord: "Shrani kot Word ↓",
    saving: "Shranjevanje …",
    savedSuccessBtn: "Shranjeno!",
    savedBannerTitle: (name: string) => `Shranjeno: ${name}`,
    saveErrorPrefix: "Datoteke ni bilo mogoče shraniti:",
    copyErrorShort: "Kopiraj napako",
    errorCrashTitle: "Program Shot2Doc se je prejšnjič nepričakovano zaprl",
    errorRuntimeTitle: "Prišlo je do napake",
    errorAutosaveNote: "Vaše delo je samodejno shranjeno. Spodnje podrobnosti lahko kopirate, da vidite ali posredujete vzrok.",
    copyErrorDetails: "Kopiraj podrobnosti napake",
    errorCopied: "Kopirano!",
    errorDismiss: "Zapri",
    errorReloadApp: "Ponovno naloži",
    openFile: "Odpri v Wordu",
    showInFolder: "Pokaži v mapi",
    settingsTitle: "Nastavitve",
    close: "Zapri",
    themeSection: "Tema",
    followWindowsTheme: "Sledi temi Windows",
    themeLight: "Svetla",
    themeDark: "Temna",
    languageSection: "Jezik",
    followWindowsLang: "Sledi sistemu Windows",
    ocrSection: "Branje besedila in črke",
    restrictCharsetLabel: "Dovoli samo slovenske in osnovne latinične črke",
    allowedCharsLabel: "Dovoljeni znaki",
    resetChars: "Privzete črke",
    wordExportSection: "Oblika Wordove datoteke",
    keepArrowBulletsLabel: "Ohrani puščice (→) namesto pik (•)",
    keepColorsLabel: "Ohrani prvotne barve besedila (potemnjeno na belem)",
    directMlLabel: "Uporabi grafično kartico, če je na voljo (DirectML)",
    customDictSection: "Vedno sprejete besede",
    customDictEmpty: "Seznam je še prazen.",
    aboutSection: "Zasebnost in licence",
    versionLabel: (v: string) => `Različica ${v}`,
    aboutText: "Popolnoma brez interneta. Uporablja PP-OCRv6 (Apache-2.0), ONNX Runtime (MIT) in slovar LibreOffice (GPL/LGPL). Vaši posnetki nikoli ne zapustijo tega računalnika.",
    diagnosticsSection: "Odpravljanje težav in dnevniki",
    copyDiagnosticsBtn: "Kopiraj diagnostiko",
    diagnosticsCopied: "Diagnostika kopirana!",
    openLogsFolderBtn: "Odpri mapo dnevnikov",
  },
} as const;

export function localizeIssueReason(reason: string, lang: Lang): string {
  if (lang === "en") return reason;
  if (reason === "A full stop is followed by a lowercase word.") {
    return "Za piko sledi beseda z malo začetnico.";
  }
  if (reason === "The end of this line is hidden behind a button.") {
    return "Konec te vrstice je zakrit za gumbom.";
  }
  if (reason === "This line is cut off at the edge.") {
    return "Ta vrstica je odrezana na robu.";
  }
  if (reason === "This line is behind the phone bar.") {
    return "Ta vrstica je bila pod zgornjo ali spodnjo vrstico telefona.";
  }
  if (reason === "This line has different styling and may be a heading or list item.") {
    return "Ta vrstica ima drugačen videz in je morda naslov ali alineja.";
  }
  const gapM = reason.match(/between screenshots (\d+) and (\d+)/);
  if (gapM) {
    return `Tukaj morda nekaj manjka, med posnetkoma ${gapM[1]} in ${gapM[2]}.`;
  }
  const timesM = reason.match(/^“([^”]+)” is not in the dictionary \((\d+) times\)\.$/);
  if (timesM) {
    return `Beseda »${timesM[1]}« ni v slovarju (${timesM[2]}×).`;
  }
  const singleM = reason.match(/^“([^”]+)” is not in the dictionary\.$/);
  if (singleM) {
    return `Beseda »${singleM[1]}« ni v slovarju.`;
  }
  const charM = reason.match(/^“([^”]+)” was uncertain when decoding characters\.$/);
  if (charM) {
    return `Pri branju črk v besedi »${charM[1]}« je bil sistem negotov.`;
  }
  return reason;
}

export function localizeDuplicateReason(keepIdx: number, dupIdx: number, reason: string, lang: Lang): string {
  if (lang === "en") return reason;
  if (reason.includes("exact same text")) {
    return `Posnetka ${keepIdx + 1} in ${dupIdx + 1} imata povsem enako besedilo.`;
  }
  return `Posnetka ${keepIdx + 1} in ${dupIdx + 1} sta videti enaka.`;
}

