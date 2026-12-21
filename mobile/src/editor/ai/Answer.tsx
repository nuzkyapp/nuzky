import { File } from 'expo-file-system';
import { Fragment } from 'react';
import { ScrollView, StyleSheet, Text, View } from 'react-native';

import { blocks, inline, linkAddress, localFile, type Block } from '../../../../src/lib/markdown';
import { exportedPath } from '../../ai';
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

/** How many points a letter of a cell takes, and the widest a column gets before its text wraps. */
const LETTER = 7.5;
const COLUMN = { min: 44, max: 190, pad: 14 };

/** A table as wide as it needs, scrolled sideways past the sheet. */
function Table({ head, rows, align }: Extract<Block, { kind: 'table' }>) {
  const widths = head.map((h, c) => {
    const longest = Math.max(h.length, ...rows.map((r) => (r[c] ?? '').length));
    return Math.min(COLUMN.max, Math.max(COLUMN.min, longest * LETTER)) + COLUMN.pad;
  });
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
  if (!new File(encodeURI(`file://${path}`)).exists) return <Words text={text} />;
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
