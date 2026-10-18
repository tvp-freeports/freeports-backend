{{- define "freeports-backend.fullname" -}}
{{- if contains .Chart.Name .Release.Name -}}
{{- .Release.Name | trunc 63 | trimSuffix "-" -}}
{{- else -}}
{{- printf "%s-%s" .Release.Name .Chart.Name | trunc 63 | trimSuffix "-" -}}
{{- end -}}
{{- end -}}

{{- define "freeports-backend.labels" -}}
helm.sh/chart: {{ printf "%s-%s" .Chart.Name .Chart.Version }}
{{ include "freeports-backend.selectorLabels" . }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end -}}

{{- define "freeports-backend.selectorLabels" -}}
app.kubernetes.io/name: {{ .Chart.Name }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}

{{/* The configuration file: the settings, without the empty optional ones. */}}
{{- define "freeports-backend.config" -}}
{{- $s := .Values.settings -}}
{{- $sources := dict "output" (required "settings.sources.output is required" $s.sources.output) "input_db" (required "settings.sources.input_db is required" $s.sources.input_db) -}}
{{- with $s.sources.additional }}{{ $_ := set $sources "additional" . }}{{ end -}}
{{- $config := dict "host" "0.0.0.0" "port" $s.port "threads" $s.threads "verbosity" $s.verbosity "sources" $sources "cors_origins" $s.cors_origins -}}
{{- with $s.formats_repo_url }}{{ $_ := set $config "formats_repo_url" . }}{{ end -}}
{{- toYaml $config -}}
{{- end -}}
