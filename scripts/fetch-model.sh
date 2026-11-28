#!/bin/sh
# Downloads the Model2Vec potion-base-8M files (MIT) that Atoshi's Decision Model
# uses for Topics. Run once; the app itself never touches the network.
set -eu
case "$(uname)" in
  Darwin) DATA="$HOME/Library/Application Support/Atoshi" ;;
  *) DATA="${XDG_DATA_HOME:-$HOME/.local/share}/atoshi" ;;
esac
DIR="$DATA/models/potion-base-8M"
mkdir -p "$DIR"
for FILE in model.safetensors tokenizer.json config.json; do
  curl -fL --progress-bar "https://huggingface.co/minishlab/potion-base-8M/resolve/main/$FILE" -o "$DIR/$FILE"
done
echo "saved to $DIR"
