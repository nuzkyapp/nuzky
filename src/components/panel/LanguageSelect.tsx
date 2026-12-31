import { yoursFirst, type Language } from "../../lib/languages";
import { chosenLanguages, rememberLanguage } from "../../lib/chosenLanguages";
import { Select } from "./SpeechControls";

const options = (languages: Language[]) =>
  languages.map(([code, name]) => (
    <option key={code} value={code}>
      {name}
    </option>
  ));

/** A menu of languages, with those the user chose before and those of the computer above the rest. */
export function LanguageSelect({ languages, value, onChange, ...rest }: { languages: Language[]; value: string; onChange: (code: string) => void; "aria-label"?: string }) {
  const { yours, others } = yoursFirst(languages, chosenLanguages(), navigator.languages);
  return (
    <Select
      {...rest}
      value={value}
      onChange={(e) => {
        rememberLanguage(e.target.value);
        onChange(e.target.value);
      }}
      data-language
    >
      {yours.length > 0 && others.length > 0 ? (
        <>
          <optgroup label="Your languages">{options(yours)}</optgroup>
          <optgroup label="More languages">{options(others)}</optgroup>
        </>
      ) : (
        options(languages)
      )}
    </Select>
  );
}
