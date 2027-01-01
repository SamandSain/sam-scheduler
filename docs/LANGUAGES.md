# Languages

SAM Scheduler speaks English and these languages: Chinese (Simplified), Dutch, French, German, Indonesian, Italian, Japanese, Korean, Persian, Polish, Portuguese (Brazil), Russian, Spanish and Turkish.

- **Choose one:** View > Language. The first time you start SAM, it uses your computer's language if it has it.
- **Your own words stay as you wrote them.** SAM translates its menus, windows, messages, column headings, reports and printed pages. It never changes your project names, activity names, codes or notes.
- **Files stay the same.** MPP, XER, XML and the other files SAM reads and writes do not depend on the language.
- **Dates** show the month name in your language. You can type dates with your own month names or the English ones.
- **Not translated yet:** some messages about reading files, and the command line. Data files (CSV, JSON, XER) stay in English, because other programs read them.
- **Persian** starts at the right edge, in the windows, the prints and the report pages, with Shamsi dates and weeks that begin on Saturday. User Preferences > Dates changes the calendar in any language.

## Correct a translation

No planner who speaks the language has checked these translations yet. If a word is not what planners say in your language, please correct it.

1. Open the file of your language in [`crates/lang/lang`](../crates/lang/lang), for example `fr.txt`.
2. Find the English text. Its translation is the line below it.
3. Change the translation and send a pull request, or tell us in an issue.

Keep these as they are in the English:

- `{}` is where SAM puts a name, a number or a date. To change their order, number them: `{1}` before `{0}`.
- `&` comes before the letter that works with the Alt key.
- `\n` is a new line.

`python tools/lang.py check fr` tells you if something is missing.

## Add a language

1. Make a file named with the language's code, such as `sv.txt`, in `crates/lang/lang`. Its first line is `# name: Svenska`.
2. `python tools/lang.py missing sv` lists every English text without a translation.
3. Add each text with its translation below it and an empty line after it.
4. Build SAM. The language is in View > Language. Texts without a translation stay in English, so you can start small.
