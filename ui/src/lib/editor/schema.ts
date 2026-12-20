/**
 * The single shared offline JSON Schema for the sample workspace.
 *
 * One bundled schema object drives completions, hover descriptions, and
 * validation (syntax errors included) for both `config/workspace.json`
 * and `config/workspace.yaml`, in both editors. The schema is passed to
 * the language services inline; its `$schema` identifier is never
 * fetched, and the services' schema request handlers refuse every URI
 * except the in-memory schema URI below (see `schema-service.ts`).
 *
 * The dialect is draft-07, the common denominator both services accept.
 * The schema contains no `$ref` at all, so nothing can chase an external
 * document. A registry test in `tests/editor-schema.test.ts` walks the
 * schema and fails if an external reference ever appears.
 */
export const SCHEMA_URI = 'inmemory://vaelstan/schemas/workspace.schema.json';

/** Document URI scheme for workspace files handed to the services. */
export const DOCUMENT_URI_PREFIX = 'inmemory://vaelstan/';

/** The two formats the shared schema understands. */
export type SchemaFormat = 'json' | 'yaml';

/** Shared schema for `workspace.json` / `workspace.yaml` documents. */
export const workspaceSchema = {
	$schema: 'http://json-schema.org/draft-07/schema#',
	title: 'fieldnotes workspace configuration',
	description:
		'Notebook settings shared by workspace.json and workspace.yaml: which folders are searched, how literal search matches, and editor preferences.',
	type: 'object',
	required: ['notebook', 'folders', 'search'],
	additionalProperties: false,
	properties: {
		notebook: {
			type: 'string',
			description: 'Notebook name shown in the workspace title. Required.',
			minLength: 1
		},
		folders: {
			type: 'array',
			description: 'Folders searched for notes, in order. Required.',
			items: { type: 'string' },
			minItems: 1
		},
		search: {
			type: 'object',
			description: 'Literal text search settings. Required.',
			required: ['literal', 'mode'],
			additionalProperties: false,
			properties: {
				literal: {
					type: 'boolean',
					description: 'Match the query character for character, never as a pattern. Required.'
				},
				caseSensitive: {
					type: 'boolean',
					description: 'Match letter case exactly when true.'
				},
				mode: {
					type: 'string',
					description: 'How the query is matched: exact text, or whole words.',
					enum: ['exact', 'words']
				}
			}
		},
		editor: {
			type: 'object',
			description: 'Editor preferences for opening files in this workspace.',
			additionalProperties: false,
			properties: {
				tabSize: {
					type: 'integer',
					description: 'Spaces inserted for a Tab keypress.',
					minimum: 1,
					maximum: 8
				},
				trimTrailingWhitespace: {
					type: 'boolean',
					description: 'Trim trailing whitespace when a file is saved.'
				}
			}
		}
	}
} as const;

/** Deep clone so neither language service can mutate the canonical object. */
export function cloneWorkspaceSchema(): Record<string, unknown> {
	return structuredClone(workspaceSchema) as Record<string, unknown>;
}

/** Service document URI for a workspace-relative path. */
export function documentUriForPath(path: string): string {
	return `${DOCUMENT_URI_PREFIX}${path}`;
}

/**
 * Which shared-schema format (if any) applies to a workspace path.
 *
 * Only the workspace configuration files carry the schema: the
 * basenames `workspace.json` / `workspace.yaml` / `workspace.yml` in any
 * folder. Test fixtures use the `*.data.json` / `*.data.yaml` forms.
 * Everything else is edited without schema features.
 */
export function schemaFormatForPath(path: string): SchemaFormat | null {
	const basename = path.slice(path.lastIndexOf('/') + 1).toLowerCase();
	if (basename === 'workspace.json' || basename.endsWith('.data.json')) return 'json';
	if (
		basename === 'workspace.yaml' ||
		basename === 'workspace.yml' ||
		basename.endsWith('.data.yaml') ||
		basename.endsWith('.data.yml')
	) {
		return 'yaml';
	}
	return null;
}
