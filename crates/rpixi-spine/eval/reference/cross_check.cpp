// Replays the scenarios of generate.mjs with the official C++ runtime, as a second reference.
//
//   clang++ -std=c++17 -O2 -ffp-contract=off -I <spine-cpp>/include cross_check.cpp <spine-cpp>/src/spine/*.cpp -o cross_check
//   ./cross_check <reference dir> <spine-runtimes/examples dir>
//
// spine-cpp computes in f32 like the candidates, while the TypeScript runtime computes in f64. The output has the
// format of frames.bin, except that attachment names are left out. Events are not recorded.
#include <spine/spine.h>

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <iostream>
#include <iterator>
#include <map>
#include <memory>
#include <set>
#include <sstream>
#include <string>
#include <vector>

using namespace spine;

namespace spine {
	SpineExtension *getDefaultExtension() { return new DefaultSpineExtension(); }
}

static std::ofstream frames;

static void u(uint32_t v) { frames.write((const char *) &v, 4); }
static void f(float v) { frames.write((const char *) &v, 4); }

static std::string slurp(const std::string &path) {
	std::ifstream in(path, std::ios::binary);
	if (!in) {
		std::cerr << "cannot read " << path << "\n";
		std::exit(1);
	}
	return {std::istreambuf_iterator<char>(in), {}};
}

static std::vector<std::string> split(const std::string &line) {
	std::vector<std::string> fields;
	std::stringstream in(line);
	for (std::string field; std::getline(in, field, '\t');) fields.push_back(field);
	return fields;
}

struct Op {
	int step;
	std::string kind;
	int track;
	bool loop;
	float delay, mix, alpha;
	bool additive;
	float eventThreshold;
	std::string name;
};

struct Part {
	uint32_t slot, page, blend;
	Color color, dark;
	bool hasDark;
	std::vector<float> positions, uvs;
	std::vector<uint32_t> indices;
};

static Color multiply(const Color &a, const Color &b) { return Color(a.r * b.r, a.g * b.g, a.b * b.b, a.a * b.a); }

template<class T, class U>
static void append(std::vector<T> &to, Array<U> &from) {
	for (size_t i = 0; i < from.size(); i++) to.push_back(from[i]);
}

// What each slot draws. SkeletonRenderer cannot be used, because it merges slots without saying which they were.
static std::vector<Part> drawnParts(Skeleton &skeleton, Atlas &atlas) {
	static SkeletonClipping clipper;
	std::vector<Part> parts;
	auto &order = skeleton.getDrawOrder().getAppliedPose();
	for (size_t i = 0; i < order.size(); i++) {
		Slot &slot = *order[i];
		SlotPose &pose = slot.getAppliedPose();
		Attachment *attachment = slot.getBone().isActive() ? pose.getAttachment() : nullptr;
		if (attachment && attachment->getRTTI().isExactly(ClippingAttachment::rtti)) {
			clipper.clipStart(skeleton, slot, static_cast<ClippingAttachment *>(attachment));
			continue;
		}
		Array<float> positions;
		Array<unsigned short> indices;
		Sequence *sequence = nullptr;
		Color color;
		if (attachment && attachment->getRTTI().isExactly(RegionAttachment::rtti)) {
			auto &region = *static_cast<RegionAttachment *>(attachment);
			sequence = &region.getSequence();
			color = region.getColor();
			positions.setSize(8, 0);
			region.computeWorldVertices(slot, region.getOffsets(pose), positions, 0, 2);
			for (int corner : {0, 1, 2, 2, 3, 0}) indices.add(corner);
		} else if (attachment && attachment->getRTTI().isExactly(MeshAttachment::rtti)) {
			auto &mesh = *static_cast<MeshAttachment *>(attachment);
			sequence = &mesh.getSequence();
			color = mesh.getColor();
			positions.setSize(mesh.getWorldVerticesLength(), 0);
			mesh.computeWorldVertices(skeleton, slot, 0, positions.size(), positions.buffer(), 0, 2);
			indices.addAll(mesh.getTriangles());
		}
		if (sequence && color.a != 0 && pose.getColor().a != 0) {
			const int frame = sequence->resolveIndex(pose);
			AtlasPage *page = static_cast<AtlasRegion *>(sequence->getRegion(frame))->getPage();
			Part part;
			part.slot = slot.getData().getIndex();
			part.page = UINT32_MAX;
			for (size_t p = 0; p < atlas.getPages().size(); p++)
				if (atlas.getPages()[p] == page) part.page = p;
			part.blend = slot.getData().getBlendMode();
			part.color = multiply(multiply(skeleton.getColor(), pose.getColor()), color);
			part.hasDark = pose.hasDarkColor();
			if (part.hasDark) part.dark = pose.getDarkColor();
			if (clipper.isClipping()) {
				clipper.clipTriangles(positions, indices, sequence->getUVs(frame), 2);
				append(part.positions, clipper.getClippedVertices());
				append(part.uvs, clipper.getClippedUVs());
				append(part.indices, clipper.getClippedTriangles());
			} else {
				append(part.positions, positions);
				append(part.uvs, sequence->getUVs(frame));
				append(part.indices, indices);
			}
			if (!part.indices.empty()) parts.push_back(part);
		}
		clipper.clipEnd(slot);
	}
	clipper.clipEnd();
	return parts;
}

static void writeFrame(int step, Skeleton &skeleton, Atlas &atlas) {
	u(step);
	auto &bones = skeleton.getBones();
	u(bones.size());
	for (size_t i = 0; i < bones.size(); i++) {
		BonePose &p = bones[i]->getAppliedPose();
		u(bones[i]->isActive());
		for (float v : {p.getA(), p.getB(), p.getC(), p.getD(), p.getWorldX(), p.getWorldY()}) f(v);
	}
	auto &slots = skeleton.getSlots();
	auto &order = skeleton.getDrawOrder().getAppliedPose();
	u(slots.size());
	for (size_t i = 0; i < order.size(); i++) u(order[i]->getData().getIndex());
	for (size_t i = 0; i < slots.size(); i++) {
		SlotPose &p = slots[i]->getAppliedPose();
		Color &c = p.getColor(), &d = p.getDarkColor();
		u(UINT32_MAX);// attachment name
		u((uint32_t) p.getSequenceIndex());
		for (float v : {c.r, c.g, c.b, c.a}) f(v);
		u(p.hasDarkColor());
		for (float v : {d.r, d.g, d.b}) f(v);
	}
	const std::vector<Part> parts = drawnParts(skeleton, atlas);
	float edges[4] = {INFINITY, INFINITY, -INFINITY, -INFINITY};
	u(parts.size());
	for (auto &part : parts) {
		for (uint32_t v : {part.slot, part.page, part.blend}) u(v);
		for (float v : {part.color.r, part.color.g, part.color.b, part.color.a}) f(v);
		u(part.hasDark);
		for (float v : {part.dark.r, part.dark.g, part.dark.b}) f(v);
		u(part.positions.size() / 2);
		for (float v : part.positions) f(v);
		for (float v : part.uvs) f(v);
		u(part.indices.size());
		for (uint32_t v : part.indices) u(v);
		for (size_t i = 0; i < part.positions.size(); i++) {
			edges[i % 2] = std::min(edges[i % 2], part.positions[i]);
			edges[2 + i % 2] = std::max(edges[2 + i % 2], part.positions[i]);
		}
	}
	if (parts.empty())
		for (int i = 0; i < 4; i++) f(NAN);
	else
		for (float v : {edges[0], edges[1], edges[2] - edges[0], edges[3] - edges[1]}) f(v);

	SkeletonBounds bounds;
	bounds.update(skeleton, true);
	auto &polygons = bounds.getPolygons();
	u(polygons.size());
	for (size_t i = 0; i < polygons.size(); i++) {
		u(polygons[i]->_count);
		for (int j = 0; j < polygons[i]->_count; j++) f(polygons[i]->_vertices[j]);
	}
}

int main(int argc, char **argv) {
	if (argc != 3) {
		std::cerr << "usage: cross_check <reference dir> <examples dir>\n";
		return 2;
	}
	const std::string root = argv[1], examples = argv[2];
	auto resolve = [&](const std::string &path) { return (path.rfind("synthetic/", 0) == 0 ? root : examples) + "/" + path; };
	frames.open(root + "/cpp-frames.bin", std::ios::binary);
	std::ofstream offsets(root + "/cpp-offsets.txt");
	std::ifstream plan(root + "/plan.txt");
	std::map<std::string, std::pair<SkeletonData *, Atlas *>> rigs;

	std::string rig;
	std::vector<std::string> skins;
	std::vector<float> gravity, wind;
	std::vector<Op> ops;
	std::set<int> samples;
	float dt = 0, defaultMix = 0, moveX = 0, moveY = 0;
	size_t count = 0;
	for (std::string line; std::getline(plan, line);) {
		auto v = split(line);
		if (v[0] == "scenario") {
			rig = v[1];
			Bone::setYDown(v[3] == "1");
			defaultMix = std::stof(v[4]);
			moveX = std::stof(v[5]);
			moveY = std::stof(v[6]);
			dt = std::stof(v[7]);
			skins.clear(), gravity.clear(), wind.clear(), ops.clear(), samples.clear();
			if (!rigs.count(rig)) {
				const std::string text = slurp(resolve(v[2])), bytes = slurp(resolve(rig));
				auto *atlas = new Atlas(text.c_str(), (int) text.size(), "", nullptr, false);
				SkeletonData *data;
				String error;
				if (rig.substr(rig.size() - 5) == ".skel") {
					SkeletonBinary loader(*atlas);
					data = loader.readSkeletonData((const unsigned char *) bytes.data(), (int) bytes.size());
					error = loader.getError();
				} else {
					SkeletonJson loader(*atlas);
					data = loader.readSkeletonData(bytes.c_str());
					error = loader.getError();
				}
				if (!data) {
					std::cerr << rig << ": " << error.buffer() << "\n";
					return 1;
				}
				rigs[rig] = {data, atlas};
			}
		} else if (v[0] == "gravity") {
			gravity = {std::stof(v[1]), std::stof(v[2])};
		} else if (v[0] == "wind") {
			wind = {std::stof(v[1]), std::stof(v[2])};
		} else if (v[0] == "skin") {
			skins.push_back(v[1]);
		} else if (v[0] == "op") {
			ops.push_back({std::stoi(v[1]), v[2], std::stoi(v[3]), v[4] == "1", std::stof(v[5]), std::stof(v[6]), std::stof(v[7]),
						   v[8] == "1", std::stof(v[9]), v.size() > 10 ? v[10] : ""});
		} else if (v[0] == "sample") {
			samples.insert(std::stoi(v[1]));
		} else if (v[0] == "run") {
			SkeletonData &data = *rigs[rig].first;
			Skeleton skeleton(data);
			Skin combined("combined");
			if (skins.size() == 1) skeleton.setSkin(skins[0].c_str());
			else if (skins.size() > 1) {
				for (auto &name : skins) combined.addSkin(*data.findSkin(name.c_str()));
				skeleton.setSkin(&combined);
			}
			skeleton.setupPoseSlots();
			if (!gravity.empty()) skeleton.setGravityX(gravity[0]), skeleton.setGravityY(gravity[1]);
			if (!wind.empty()) skeleton.setWindX(wind[0]), skeleton.setWindY(wind[1]);
			AnimationStateData mixes(data);
			mixes.setDefaultMix(defaultMix);
			AnimationState state(mixes);
			offsets << frames.tellp() << "\n";
			for (int step = 0; step <= *samples.rbegin(); step++) {
				for (auto &op : ops) {
					if (op.step != step) continue;
					TrackEntry &entry = op.kind == "set" ? state.setAnimation(op.track, op.name.c_str(), op.loop)
						: op.kind == "add"				 ? state.addAnimation(op.track, op.name.c_str(), op.loop, op.delay)
														 : state.setEmptyAnimation(op.track, op.mix);
					entry.setAlpha(op.alpha);
					entry.setAdditive(op.additive);
					entry.setEventThreshold(op.eventThreshold);
				}
				const float delta = step == 0 ? 0 : dt;
				state.update(delta);
				skeleton.update(delta);
				state.apply(skeleton);
				skeleton.setPosition(skeleton.getX() + moveX, skeleton.getY() + moveY);
				skeleton.updateWorldTransform(Physics_Update);
				if (samples.count(step)) writeFrame(step, skeleton, *rigs[rig].second);
			}
			count++;
		}
	}
	std::cout << "spine-cpp: " << count << " scenarios\n";
	// Loaded data lives until exit.
	return 0;
}
