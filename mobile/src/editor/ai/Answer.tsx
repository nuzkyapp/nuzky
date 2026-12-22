import { File } from 'expo-file-system';
import { Fragment, useState } from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';

import { blocks, inline, linkAddress, localFile, type Block } from '../../../../src/lib/markdown';
import { exportedPath } from '../../ai';
import { fileUri } from '../../engine';
import { color, font } from '../../theme';
import { openMade } from './made';

/** The AI's answer with the Markdown it writes, read as on the desktop. A link to a file it exported opens that file;
 * any other shows its address after the text and opens nothing, as what the web says may steer the AI. */
export function Answer({ text }: { text: string }) {
  return (
    <View style={styles.answer}>
      {blocks(text).map((block, i) => (
        <Part key={i} block={block} />
      ))}
    </View>
  );
}

function Part({ block }: { block: Block }) {
  if (block.kind === 'code')
    return (
      <ScrollView horizontal showsHorizontalScrollIndicator={false} style={styles.block} contentContainerStyle={styles.blockInside}>
        <Text selectable style={styles.blockText}>
          {block.text}
        </Text>
      </ScrollView>
    );
  if (block.kind === 'table') return <Table {...block} />;
  if (block.kind === 'list')
    return (
      <View style={styles.list}>
        {block.items.map((item, i) => (
          <View key={i} style={styles.item}>
            <Text style={styles.marker}>{block.start === null ? '•' : `${block.start + i}.`}</Text>
            <Text selectable style={[styles.text, styles.flex]}>
              <Words text={item} />
            </Text>
          </View>
        ))}
      </View>
    );
  return (
    <Text selectable style={[styles.text, block.heading && styles.strong]}>
      <Words text={block.text} />
    </Text>
  );
}

/** The room after a column, and the widest one with it before its text wraps. */
const COLUMN = { max: 204, pad: 14 };

/** A table as wide as it needs, scrolled sideways past the sheet. Its columns are drawn once out of sight for their widths. */
function Table({ head, rows, align }: Extract<Block, { kind: 'table' }>) {
  const [widths, setWidths] = useState<Record<number, number>>({});
  const row = (cells: string[], key: number, top: boolean) => (
    <View key={key} style={[styles.row, !top && styles.rowLine]}>
      {head.map((_, c) => (
        <Text key={c} selectable style={[styles.cell, top && styles.cellHead, { width: widths[c], textAlign: align[c] }]}>
          <Words text={cells[c] ?? ''} />
        </Text>
      ))}
    </View>
  );
  return (
    <ScrollView horizontal showsHorizontalScrollIndicator={false}>
      <View>
        <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" pointerEvents="none" style={styles.measured}>
          {head.map((_, c) => (
            <View
              key={c}
              onLayout={({ nativeEvent: { layout } }) => setWidths((all) => ({ ...all, [c]: Math.ceil(layout.width) }))}
              style={styles.column}>
              {[head, ...rows].map((cells, r) => (
                <Text key={r} style={[styles.cell, r === 0 && styles.cellHead]}>
                  <Words text={cells[c] ?? ''} />
                </Text>
              ))}
            </View>
          ))}
        </View>
        {row(head, -1, true)}
        {rows.map((cells, i) => row(cells, i, false))}
      </View>
    </ScrollView>
  );
}

/** Bold, italics, inline code and links in one line of text. */
function Words({ text }: { text: string }) {
  return inline(text).map((part, i) => {
    if (typeof part === 'string') return <Fragment key={i}>{part}</Fragment>;
    if (part.kind === 'link') return <Link key={i} text={part.text} dest={part.dest} />;
    return (
      <Text key={i} style={styles[part.kind]}>
        {part.text}
      </Text>
    );
  });
}

function Link({ text, dest }: { text: string; dest: string }) {
  const file = localFile(dest);
  if (!file)
    return (
      <>
        <Words text={text} /> ({linkAddress(dest)})
      </>
    );
  const path = exportedPath(file.split('/').pop()!);
  if (!new File(fileUri(path)).exists) return <Words text={text} />;
  return (
    <Text accessibilityRole="link" onPress={() => openMade({ path })} style={styles.link}>
      {text}
    </Text>
  );
}

const styles = StyleSheet.create({
  answer: { gap: 8 },
  flex: { flex: 1 },
  text: { color: color.fg, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
  strong: { fontFamily: font.semibold },
  em: { fontStyle: 'italic' },
  code: { backgroundColor: '#ffffff14', fontFamily: font.mono, fontSize: 12 },
  block: { flexGrow: 0, borderRadius: 10, backgroundColor: '#ffffff0f' },
  blockInside: { paddingVertical: 8, paddingHorizontal: 10 },
  blockText: { color: color.fg, fontFamily: font.mono, fontSize: 12, lineHeight: 18 },
  link: { color: color.accent },
  list: { gap: 4 },
  item: { flexDirection: 'row', gap: 8, paddingLeft: 2 },
  marker: { color: color.muted, fontFamily: font.regular, fontSize: 14, lineHeight: 20, fontVariant: ['tabular-nums'] },
  measured: { position: 'absolute', flexDirection: 'row', opacity: 0 },
  column: { maxWidth: COLUMN.max },
  row: { flexDirection: 'row' },
  rowLine: { borderTopWidth: 1, borderTopColor: '#ffffff12' },
  cell: {
    paddingVertical: 6,
    paddingRight: COLUMN.pad,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 13,
    lineHeight: 18,
    fontVariant: ['tabular-nums'],
  },
  cellHead: { color: color.muted, fontFamily: font.medium, fontSize: 12 },
});
